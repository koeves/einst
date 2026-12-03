//! UI regression walk (run before every merge, CI job `ui`): every editor
//! page is hovered, right-clicked, clicked and dragged on a grid of points,
//! and every frame the window would show must equal a full render; menus
//! for large areas open at the pointer, no wider than 400 px
//! (`dreist_gui::uitest`).
//!
//!     cargo test --release -p einst-editor --lib ui_walk -- --ignored

use crate::{Editor, Model, project};
use dreist_gui::app::{App, UiEvent};
use dreist_gui::tiny_skia::Pixmap;
use dreist_gui::uitest::{Harness, Report, Walk, walk_page};

struct Hosted(Editor);

impl Harness for Hosted {
    fn app(&mut self) -> &mut App {
        &mut self.0.app
    }
    fn handle(&mut self, ev: &UiEvent) {
        self.0.handle(ev);
    }
    /// What the plugin's link does each frame with the transport stopped.
    fn frame(&mut self) {
        let _ = self.0.take_commands();
        self.0.set_playback(false, [None; 8], None);
        self.0.update_meters(&dreist_engine::Meters::default());
        self.0.animate();
    }
    fn render_frame(&mut self, scale: f32) -> Pixmap {
        self.0.render_frame(scale).clone()
    }
    fn render(&mut self, scale: f32) -> Pixmap {
        self.0.render(scale)
    }
}

/// Editor page ids (`Model::editor_tab`) with the utility tab shown beside.
const PAGES: [(&str, usize, usize); 9] =
    [("pattern", 0, 0), ("scenes", 1, 1), ("song", 2, 0), ("pads", 3, 0), ("layer mixer", 4, 0), ("pad mixer", 5, 0), ("engine mixer", 6, 1), ("global mixer", 7, 0), ("sampler", 8, 0)];

#[test]
#[ignore = "a few minutes in a release build: the CI job ui runs it"]
fn every_page_repaints_and_places_menus_right() {
    crate::app::test_setup();
    let Ok(ed) = Editor::new(dreist_gui::skin::default_theme(), Model::new(project::new_document())) else { return };
    let mut h = Hosted(ed);
    let walk = Walk::default();
    let mut report = Report::default();
    // DREIST_UI_WALK=song,pads walks just those pages.
    let only = std::env::var("DREIST_UI_WALK").ok();
    for (name, tab, utility) in PAGES {
        if only.as_ref().is_some_and(|o| !o.split(',').any(|p| p == name)) {
            continue;
        }
        h.0.model.editor_tab = tab;
        h.0.model.utility_tab = utility;
        h.0.sync();
        walk_page(&mut h, name, &walk, &mut report);
    }
    eprintln!("UI walk: {} interactions, {} partial frames compared, {} menus", report.interactions, report.frames, report.menus);
    assert!(report.menus > 0 && report.frames > 0, "the walk reached no menus or partial frames");
    report.assert_clean(40);
}
