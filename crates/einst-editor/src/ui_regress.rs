//! UI regression suite: the editor driven through the window's pointer and
//! key calls, every frame checked against a complete fresh frame
//! (`dreist_gui::uicheck`). Runs on synthetic content, so it needs no
//! factory content and runs in CI.

use crate::Editor;
use crate::model::Model;
use dreist_gui::Ctrl;
use dreist_gui::app::{App, UiEvent};
use dreist_gui::keys::Target;
use dreist_gui::tiny_skia::Pixmap;
use dreist_gui::uicheck::{Driver, Subject};

/// The editor as the window host drives it (`window::Hosted`): commands go
/// out after each event and each frame. With `playing`, each frame moves
/// the playhead a step, as the engine's feed does.
struct Hosted {
    ed: Editor,
    playing: bool,
    step: u32,
}

impl Target for Hosted {
    fn app(&mut self) -> &mut App {
        &mut self.ed.app
    }
    fn event(&mut self, ev: &UiEvent) {
        self.ed.handle(ev);
        let _ = self.ed.take_commands();
    }
}

impl Subject for Hosted {
    fn frame(&mut self) {
        self.ed.poll_waveforms();
        let _ = self.ed.take_commands();
        if self.playing {
            self.step = (self.step + 1) % 16;
            self.ed.set_playback(true, [Some(self.step); 8], Some(self.step as f64 / 4.0));
        }
    }
    fn render(&mut self, scale: f32) -> &Pixmap {
        self.ed.render_frame(scale)
    }
}

fn driver(scale: f32) -> Option<Driver<Hosted>> {
    crate::app::test_setup();
    let ed = Editor::new(dreist_gui::skin::default_theme(), Model::new(crate::project::new_document())).ok()?;
    Some(Driver::new(Hosted { ed, playing: false, step: 0 }, scale))
}

/// Controls a sweep leaves alone: the rhythm insert menu is taller than
/// the smallest window (menus do not scroll yet).
fn skip(c: &Ctrl) -> bool {
    c.name == "InsertButton"
}

/// Clicks every control of the main window outside the tab pages, then
/// presses Escape (`Driver::sweep`).
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn sweep_the_window() {
    let Some(mut d) = driver(1.0) else { return };
    d.sweep(&[], true, &skip);
    d.assert_clean();
}

/// Clicks every control of one tab page (`group`: the pages and their tab
/// buttons). One test a page, so the pages run in parallel.
fn sweep_page(group: (&str, &str), i: usize) {
    let Some(mut d) = driver(1.0) else { return };
    let count = d.app().root.find(group.1).map_or(0, |b| b.children.len());
    assert!(i < count, "{} has {count} tabs", group.1);
    d.sweep_tab(group.0, group.1, i, true, &skip);
    d.assert_clean();
}

const PAGES: (&str, &str) = ("MainTabs", "MainTabButtons");
const UTILITIES: (&str, &str) = ("BrowserTabs", "BrowserTabButtons");

macro_rules! sweeps {
    ($group:ident: $($name:ident $i:literal),*) => {
        $(
            #[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
            fn $name() {
                sweep_page($group, $i);
            }
        )*
    };
}

sweeps!(PAGES: sweep_page_0 0, sweep_page_1 1, sweep_page_2 2, sweep_page_3 3, sweep_page_4 4, sweep_page_5 5, sweep_page_6 6, sweep_page_7 7, sweep_page_8 8);
sweeps!(UTILITIES: sweep_utility_0 0, sweep_utility_1 1);

/// The sweeps above cover every tab.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn sweeps_cover_every_tab() {
    let Some(mut d) = driver(1.0) else { return };
    for (group, n) in [(PAGES, 9), (UTILITIES, 2)] {
        assert_eq!(d.app().root.find(group.1).map_or(0, |b| b.children.len()), n, "{}", group.1);
    }
}

/// Clicks the open menu's item starting with `label`.
fn pick(d: &mut Driver<Hosted>, label: &str) {
    use dreist_gui::app::MouseButton;
    let m = d.app().menu.clone().unwrap_or_else(|| panic!("a menu with {label}"));
    let i = m.items.iter().position(|s| s.starts_with(label)).unwrap_or_else(|| panic!("{label} in {:?}", m.items));
    let h = m.height() / m.items.len() as f32;
    d.step(format!("pick {label}"));
    d.click_at(m.x + 10.0, m.y + h * (i as f32 + 0.5), MouseButton::Left);
}

/// [re:4c1d6e]: the pad menu's sub menus open beside their item while the
/// pointer is over it and the pad menu stays; a plain item closes it,
/// and a pick there acts on the pad. Each frame checked.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn pad_sub_menus_cascade_beside_their_item() {
    let Some(mut d) = driver(1.0) else { return };
    d.resize(1400, 1000);
    let pad = d.app().root.path_of("EditorPads").map(|m| [m, vec![0]].concat()).expect("pads");
    d.step("right click the pad");
    d.right_click(&pad);
    let root = d.app().menu.clone().expect("pad menu");
    let row = |label: &str| {
        let i = root.items.iter().position(|s| s.starts_with(label)).unwrap_or_else(|| panic!("{label} in {:?}", root.items));
        (i, root.x + 10.0, root.y + 20.0 * i as f32 + 10.0)
    };
    let (clone, x, y) = row("Clone using pitching");
    d.step("point at Clone using pitching");
    d.move_to(x, y);
    let m = d.app().menu.clone().expect("open");
    assert_eq!(m.level(), 1, "a sub menu");
    assert_eq!(m.parents[0].hover, Some(clone), "the pad menu stays, its item lit");
    assert!(m.x == root.x + root.w - 2.0 || m.x == root.x + 2.0 - m.w, "beside the pad menu: {} {} {}", m.x, root.x, root.w);
    assert_eq!(m.y, (root.y + 20.0 * clone as f32 - 4.0).min(d.app().root.rect.h as f32 - m.height()));
    let (_, x, y) = row("Lock pad");
    d.step("point at Lock pad");
    d.move_to(x, y);
    assert_eq!(d.app().menu.as_ref().map(|m| m.level()), Some(0), "the sub menu closed");
    d.step("click Lock pad");
    d.click_at(x, y, dreist_gui::app::MouseButton::Left);
    assert!(d.app().menu.is_none());
    let e = d.s.ed.model.engine;
    assert!(crate::padmenu::pad_locked(&d.s.ed.model, e, 0), "the pad menu's pick acts on the pad");
    d.assert_clean();
}

/// The pad menu's layer sub menus open beside the item that opened them
/// ([re:4c1d6e]), not back under the pad.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn pad_layer_menus_open_at_the_pointer() {
    use dreist_gui::keys::Key;
    let (dir, files) = samples("pad-submenus");
    let Some(mut d) = driver(1.0) else { return };
    // Tall enough that a menu under the pad is not pushed in from the
    // window's bottom edge.
    d.resize(1400, 1000);
    let pad = d.app().root.path_of("EditorPads").map(|m| [m, vec![0]].concat()).expect("pads");
    let (x, y) = d.centre(&pad);
    d.step("drop a sample on a pad");
    d.drop_files(x, y, vec![files[0].clone()]);
    for item in ["Clear pad layer", "Copy sample path", "Open parent folder in browser", "Save layer sample"] {
        d.step("right click the pad");
        d.right_click(&pad);
        pick(&mut d, item);
        assert!(d.app().menu.is_some(), "{item} opens a sub menu");
        d.key(Key::Named("Escape"));
    }
    let _ = std::fs::remove_dir_all(&dir);
    d.assert_clean();
}

/// Same as koeves/dreist#248: the play mode and choke menus take the first
/// pick on the new document's untouched layer and show it, each frame
/// checked.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn play_mode_and_choke_menus_take_the_first_pick() {
    let Some(mut d) = driver(1.0) else { return };
    d.frame();
    // The tab that shows the layer's setup.
    let tabs = d.app().root.path_of(PAGES.1).expect("tabs");
    for i in 0..d.app().ctrl(&tabs).map_or(0, |c| c.children.len()) {
        if shown_named(&mut d, "PlayModeCombo").is_some() {
            break;
        }
        d.step(format!("tab {i}"));
        d.click(&[tabs.clone(), vec![i]].concat());
    }
    for (menu, label) in [("PlayModeCombo", "Looping"), ("CutModeCombo", "Engine group 2")] {
        let path = shown_named(&mut d, menu).unwrap_or_else(|| panic!("{menu} on screen"));
        d.step(format!("pick {label} in {menu}"));
        d.click(&path);
        pick(&mut d, label);
        d.settle(2);
        assert_eq!(d.app().ctrl(&path).unwrap().text, label, "{menu} shows the pick");
    }
    let (e, p, l) = (d.s.ed.model.engine, d.s.ed.model.pad[0], d.s.ed.model.layer[0]);
    let n = d.s.ed.model.layer_node(e, p, l).expect("the layer");
    assert_eq!(n.attr("PlaybackMode").map(dreist_dsp::voice::PlaybackMode::canonical), Some("Looping"));
    assert_eq!(n.attr("CutMode"), Some("Engine group 2"));
    d.assert_clean();
}

/// Six short WAVs in a fresh folder.
fn samples(name: &str) -> (std::path::PathBuf, Vec<std::path::PathBuf>) {
    let dir = std::env::temp_dir().join(format!("einst-uiregress-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut files = Vec::new();
    for (i, n) in [4410usize, 22050, 1000, 8000, 300, 2000].into_iter().enumerate() {
        let f = dir.join(format!("hit {i}.wav"));
        let v: Vec<f32> = (0..n).map(|k| (k as f32 * 0.05 * (i + 1) as f32).sin() * (1.0 - k as f32 / n as f32)).collect();
        dreist_engine::write_wav(&f, 44100, &v, &v).unwrap();
        files.push(f);
    }
    (dir, files)
}

/// Points spread over the control at `path` (`cols` x `rows`, inside it).
fn lattice(d: &mut Driver<Hosted>, path: &[usize], cols: usize, rows: usize) -> Vec<(f32, f32)> {
    let r = d.app().abs_rect(path);
    let mut out = Vec::new();
    for j in 0..rows {
        for i in 0..cols {
            out.push((r.x as f32 + r.w as f32 * (i as f32 + 0.5) / cols as f32, r.y as f32 + r.h as f32 * (j as f32 + 0.5) / rows as f32));
        }
    }
    out
}

fn by_overload(c: &Ctrl, overload: &str, path: &mut Vec<usize>) -> Option<Vec<usize>> {
    if c.overload == overload && c.visible {
        return Some(path.clone());
    }
    for (i, k) in c.children.iter().enumerate() {
        path.push(i);
        if let Some(p) = by_overload(k, overload, path) {
            return Some(p);
        }
        path.pop();
    }
    None
}

/// The paths of the controls named `name`.
fn named(c: &Ctrl, name: &str, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    if c.name == name {
        out.push(path.clone());
    }
    for (i, k) in c.children.iter().enumerate() {
        path.push(i);
        named(k, name, path, out);
        path.pop();
    }
}

/// The shown control named `name`.
fn shown_named(d: &mut Driver<Hosted>, name: &str) -> Option<Vec<usize>> {
    let mut all = Vec::new();
    named(&d.app().root, name, &mut Vec::new(), &mut all);
    all.into_iter().find(|p| d.app().shown(p))
}

fn find(d: &mut Driver<Hosted>, overload: &str) -> Option<Vec<usize>> {
    by_overload(&d.app().root, overload, &mut Vec::new())
}

/// Every step of everyday work on synthetic content: samples dropped on
/// pads, pads played, steps set and cleared (stopped and playing), the
/// grid's menu, knob drags, the browser's list by mouse, keys and wheel.
fn everyday_work(d: &mut Driver<Hosted>, dir: &std::path::Path, files: &[std::path::PathBuf]) {
    use dreist_gui::app::MouseButton;
    use dreist_gui::keys::Key;
    // Samples onto the first pads, then each pad clicked.
    let pads: Vec<Vec<usize>> = {
        let app = d.app();
        app.root.path_of("EditorPads").map(|m| (0..app.ctrl(&m).map_or(0, |c| c.children.len())).map(|i| [m.clone(), vec![i]].concat()).collect()).unwrap_or_default()
    };
    assert!(pads.len() >= 4, "pads");
    for (pad, file) in pads.iter().zip(files).take(4) {
        let (x, y) = d.centre(pad);
        d.step(format!("drop {} on a pad", file.display()));
        d.drop_files(x, y, vec![file.clone()]);
    }
    for pad in pads.iter().take(6) {
        d.step("click a pad");
        d.click(pad);
    }
    // Steps set, then cleared, stopped and playing.
    let grid = find(d, "PatternGrid").expect("pattern grid");
    let points = lattice(d, &grid, 8, 4);
    for playing in [false, true] {
        d.s.playing = playing;
        for &(x, y) in points.iter().chain(&points) {
            d.step(format!("click step at {x},{y} (playing {playing})"));
            d.click_at(x, y, MouseButton::Left);
        }
    }
    d.s.playing = false;
    d.s.ed.set_playback(false, [None; 8], None);
    d.frame();
    // A painted row of steps, the grid's menu, the wheel.
    let (a, b) = (points[0], points[7]);
    d.step("paint steps by dragging");
    d.drag(a, b, 6);
    d.step("right click the grid");
    d.click_at(points[9].0, points[9].1, MouseButton::Right);
    d.key(Key::Named("Escape"));
    d.step("wheel over the grid");
    d.move_to(points[10].0, points[10].1);
    d.wheel(0.0, -2.0);
    d.wheel(0.0, 2.0);
    // Knob drags.
    let knobs: Vec<Vec<usize>> = {
        let all = d.controls(&[]);
        let app = d.app();
        all.into_iter().filter(|p| app.ctrl(p).is_some_and(|c| c.class.contains("Knob") || c.class.contains("Slider"))).step_by(5).take(12).collect()
    };
    for k in knobs {
        let label = d.describe(&k);
        let (x, y) = d.centre(&k);
        d.step(format!("drag {label}"));
        d.drag((x, y), (x + 3.0, y - 40.0), 4);
        d.drag((x, y), (x, y + 20.0), 2);
    }
    // The browser: a folder of samples, rows clicked, keys, the wheel.
    // (The folder opened as a typed path would open it.)
    d.step("browse the samples folder");
    if let Some(b) = d.s.ed.browser.as_mut() {
        b.browse(dir.to_path_buf());
    }
    d.s.ed.sync();
    d.frame();
    if let Some(list) = find(d, "BrowserFileList") {
        let r = d.app().abs_rect(&list);
        for row in 0..files.len() {
            let (x, y) = (r.x as f32 + 30.0, r.y as f32 + 8.0 + 16.0 * row as f32);
            d.step(format!("click browser row {row}"));
            d.click_at(x, y, MouseButton::Left);
        }
        for k in ["Up", "Up", "Down", "Down", "Down"] {
            d.step(format!("browser {k}"));
            d.key(Key::Named(k));
        }
        d.step("browser wheel");
        d.wheel(0.0, -3.0);
        d.wheel(-2.0, 0.0);
        d.wheel(2.0, 3.0);
    }
    // Undo and redo of all that.
    for _ in 0..3 {
        d.step("undo");
        d.cmd_key("z");
    }
}

/// Window size (`None`: the editor's own), display scale, UI scale.
type Config = (Option<(i32, i32)>, f32, i32);

fn run_configs(name: &str, configs: &[Config]) {
    for (k, &(size, scale, ui)) in configs.iter().enumerate() {
        let (dir, files) = samples(&format!("{name}-{k}"));
        let Some(mut d) = driver(scale) else { return };
        d.s.ed.modals.options.set("LastEditorScaleFactor", ui);
        d.s.ed.sync();
        d.step(format!("UI scale {ui}%"));
        d.frame();
        if let Some((w, h)) = size {
            d.resize(w, h);
        }
        everyday_work(&mut d, &dir, &files);
        song_work(&mut d);
        let _ = std::fs::remove_dir_all(&dir);
        let f = d.take_failures();
        assert!(f.is_empty(), "size {size:?}, scale {scale}, UI scale {ui}%:\n{}", f.iter().map(|f| format!("  {f}")).collect::<Vec<_>>().join("\n"));
    }
}

#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn everyday_work_at_the_default_size() {
    run_configs("default", &[(None, 1.0, 100), (None, 2.0, 100)]);
}

#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn everyday_work_small_and_large() {
    run_configs("sizes", &[(Some(dreist_gui::app::MIN_WINDOW), 2.0, 100), (Some((1920, 1200)), 1.0, 100)]);
}

#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn everyday_work_at_fractional_ui_scales() {
    run_configs("ui-scales", &[(None, 1.0, 125), (Some((1300, 800)), 2.0, 150)]);
}

/// The main menu's Keep slice info in the settings folder, picked (each
/// frame checked), shows its check mark; the slicer's Done then saves into
/// that folder, not next to the sample.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn slice_info_folder_option() {
    use dreist_gui::keys::Key;
    let (dir, files) = samples("slice-info");
    let store = dir.join("Slice Info Store");
    let places = dreist_engine::gsa::Places { folder: Some(store), keep: true };
    dreist_engine::gsa::with_places(places.clone(), || {
        let Some(mut d) = driver(1.0) else { return };
        let grid = shown_named(&mut d, "GridButton").expect("main menu button");
        let label = "Keep slice info in the settings folder";
        let item = |d: &mut Driver<Hosted>| {
            d.step("open the main menu");
            d.click(&grid);
            let m = d.app().menu.clone().expect("main menu");
            let i = m.items.iter().position(|s| s.ends_with(label)).expect("menu item");
            (m, i)
        };
        let (m, i) = item(&mut d);
        assert_eq!(m.items[i], label, "off by default");
        d.step("pick it");
        d.app().menu = None;
        d.s.event(&UiEvent::MenuSelected { anchor: m.anchor.clone(), name: "GridButton".into(), index: i });
        d.frame();
        let (m, i) = item(&mut d);
        assert!(m.items[i].starts_with(dreist_gui::menu::CHECK), "checked: {:?}", m.items[i]);
        d.key(Key::Named("Escape"));
        d.frame();
        d.step("open the slicer and press Done");
        assert!(d.s.ed.open_slicer(&files[1]));
        d.settle(30);
        let ov = d.app().root.path_of("SlicerOverlay").expect("slicer");
        let done = [ov.clone(), d.app().ctrl(&ov).and_then(|c| c.path_of("DoneButton")).expect("Done")].concat();
        d.s.event(&UiEvent::Clicked { path: done, name: "DoneButton".into(), id: 0, on: false });
        d.settle(30);
        assert!(places.stored(&files[1]).is_some_and(|p| p.is_file()), "saved in the folder");
        assert!(!files[1].with_extension("gsa").exists(), "nothing next to the sample");
        d.assert_clean();
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Any part of the window repainted alone gives the pixels a whole frame
/// gives, at whole and fractional scales.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn repainted_areas_match_whole_frames() {
    for scale in [1.0f32, 2.0, 0.75, 1.25, 1.5, 1.75, 2.5, 3.0] {
        let Some(mut d) = driver(scale) else { return };
        let (w, h) = d.app().size();
        for k in 0..60 {
            let r = dreist_gui::Rect::new((k * 97) % (w - 100), (k * 53) % (h - 60), 20 + (k * 31) % 300, 8 + (k * 17) % 120);
            d.step(format!("repaint {r:?} at scale {scale}"));
            d.app().invalidate_rect(r);
            d.frame();
        }
        d.assert_clean();
    }
}

/// Opens the editor tab whose page holds a control with `overload`.
fn open_tab_with(d: &mut Driver<Hosted>, overload: &str) -> Option<Vec<usize>> {
    let buttons = d.app().root.path_of("MainTabButtons")?;
    // The slicer (opened by the browser's work) keeps the pages off: cancel it.
    if d.app().ctrl(&buttons)?.children.iter().any(|b| !b.enabled) {
        let cancel = shown_named(d, "CancelButton");
        if let Some(c) = cancel {
            d.step("cancel the slicer");
            d.click(&c);
        }
    }
    let n = d.app().ctrl(&buttons)?.children.len();
    for i in 0..n {
        let b = [buttons.clone(), vec![i]].concat();
        d.step(format!("open tab {i}"));
        d.click(&b);
        if let Some(p) = find(d, overload).filter(|p| d.app().shown(p)) {
            return Some(p);
        }
    }
    None
}

/// Scenes launched while the song plays (not recording) leave the song
/// view as it was (as Dreist #184); each frame checked while it plays on.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn scene_launches_leave_the_song_view_alone() {
    use dreist_engine::songrec::SongEvent;
    let run = |scenes: bool| {
        let mut d = driver(1.0)?;
        let body = open_tab_with(&mut d, "SongBody").expect("song view");
        if let Some(power) = d.app().root.path_of("PowerButton").filter(|p| d.s.ed.app.shown(p)) {
            d.step("song mode on");
            d.click(&power);
        }
        d.s.playing = true;
        for k in 0..24 {
            if scenes && k == 4 {
                d.step("launch a scene on every track");
                let starts: Vec<SongEvent> = (0..8).map(|t| SongEvent::Started { track: t, pattern: t, time: 1.0, recording: false, phase: 0.0 }).collect();
                d.s.ed.song_events(&starts);
            }
            if scenes && k == 12 {
                d.step("the next scene stops every track's pattern");
                let stops: Vec<SongEvent> = (0..8).map(|t| SongEvent::Stopped { track: t, pattern: t, time: 3.0, recording: false }).collect();
                d.s.ed.song_events(&stops);
            }
            d.step(format!("song plays, frame {k}"));
            d.frame();
        }
        d.assert_clean();
        let r = d.app().abs_rect(&body);
        d.s.ed.app.dirty = true;
        let px = d.s.ed.render_frame(1.0).clone();
        Some((r.y..r.y + r.h).flat_map(|y| (r.x..r.x + r.w).map(move |x| (x, y))).map(|(x, y)| px.pixel(x as u32, y as u32)).collect::<Vec<_>>())
    };
    let (Some(plain), Some(with_scenes)) = (run(false), run(true)) else { return };
    assert!(plain == with_scenes, "the song view shows no parts for scene launches");
}

/// Cmd (Ctrl) + wheel over the song zooms in and out about the pointer,
/// one zoom button step per notch, and the plain wheel still scrolls; each
/// frame checked.
#[test]
#[ignore = "UI regression suite: cargo test --lib ui_regress -- --ignored"]
fn song_cmd_wheel_zooms_about_the_pointer() {
    for scale in [1.0f32, 1.5] {
        let Some(mut d) = driver(scale) else { return };
        let body = open_tab_with(&mut d, "SongBody").expect("song view");
        // Song off, a blackout panel covers the body.
        if let Some(power) = d.app().root.path_of("PowerButton").filter(|p| d.s.ed.app.shown(p)) {
            d.step("song mode on");
            d.click(&power);
        }
        let r = d.app().abs_rect(&body);
        let x = r.x as f32 + r.w as f32 * 0.6;
        d.move_to(x, r.y as f32 + r.h as f32 / 2.0);
        let view = |d: &mut Driver<Hosted>| d.s.ed.song.as_ref().expect("song panel").view();
        let qn = |(zoom, scroll): (f32, f32)| (x - r.x as f32) / zoom + scroll;
        let (z0, s0) = view(&mut d);
        let under = qn((z0, s0));
        let wheel = |d: &mut Driver<Hosted>, cmd: bool, ctrl: bool, dy: f32| {
            d.app().mods.cmd = cmd;
            d.app().mods.ctrl = ctrl;
            d.wheel(0.0, dy);
            d.app().mods.cmd = false;
            d.app().mods.ctrl = false;
        };
        d.step("cmd + wheel up zooms in");
        wheel(&mut d, true, false, 1.0);
        let v = view(&mut d);
        assert_eq!(v.0, z0 * 2.0, "one notch = one zoom button step");
        assert!((qn(v) - under).abs() < 1e-3, "quarter note {under} stays under the pointer, now {}", qn(v));
        d.step("ctrl + wheel up zooms in again");
        wheel(&mut d, false, true, 1.0);
        let v = view(&mut d);
        assert_eq!(v.0, z0 * 4.0);
        assert!((qn(v) - under).abs() < 1e-3, "quarter note {under} stays under the pointer, now {}", qn(v));
        d.step("cmd + wheel down zooms out");
        wheel(&mut d, true, false, -1.0);
        let v = view(&mut d);
        assert_eq!(v.0, z0 * 2.0);
        assert!((qn(v) - under).abs() < 1e-3, "quarter note {under} stays under the pointer, now {}", qn(v));
        d.step("the plain wheel scrolls without zooming");
        wheel(&mut d, false, false, -1.0);
        let w = view(&mut d);
        assert_eq!(w.0, v.0, "no zoom without the modifier");
        assert!(w.1 > v.1, "scrolled right: {} -> {}", v.1, w.1);
        d.assert_clean();
    }
}

/// The song view: parts made by clicks, moved, resized and phased by drags
/// (each drag step checked), the parts' and the empty space's menus.
fn song_work(d: &mut Driver<Hosted>) {
    use dreist_gui::app::MouseButton;
    use dreist_gui::keys::Key;
    let body = open_tab_with(d, "SongBody").expect("song view");
    // Song mode on (the blackout's Activate button).
    if let Some(power) = d.app().root.path_of("PowerButton").filter(|p| d.s.ed.app.shown(p)) {
        d.step("song mode on");
        d.click(&power);
    }
    let r = d.app().abs_rect(&body);
    // Rows start below the 20 px timeline; parts go on the first rows.
    let row = |k: usize| r.y as f32 + 20.0 + 10.0 + 30.0 * k as f32;
    let col = |k: usize| r.x as f32 + 15.0 + r.w as f32 * 0.12 * k as f32;
    for (rk, ck) in [(0, 0), (0, 2), (1, 1), (2, 3)] {
        d.step(format!("new part at row {rk}, column {ck}"));
        d.click_at(col(ck), row(rk), MouseButton::Left);
    }
    // Move, resize from the end, move again (several moves each).
    for (from, to) in [((col(0) + 8.0, row(0)), (col(1) + 30.0, row(1))), ((col(2) + 8.0, row(0)), (col(2) + 60.0, row(0))), ((col(3) + 8.0, row(2)), (col(0) + 8.0, row(2) + 3.0))] {
        d.step(format!("drag a part from {from:?} to {to:?}"));
        d.drag(from, to, 8);
    }
    // Parts dragged up and down across rows (the selected lane follows),
    // then out over the track headers.
    for (from, to) in [((col(1) + 30.0, row(1)), (col(1) + 30.0, row(3))), ((col(1) + 30.0, row(3)), (col(1) + 30.0, row(0))), ((col(1) + 30.0, row(0)), (r.x as f32 - 40.0, row(2)))] {
        d.step(format!("drag a part across rows from {from:?} to {to:?}"));
        d.drag(from, to, 10);
    }
    // A part dragged out past each edge of the grid (over the track
    // headers, the ruler, below and to the right) and back.
    let part = (col(1) + 30.0, row(1));
    let (x0, y0, x1, y1) = (r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32);
    for out in [(x0 - 80.0, part.1), (part.0, y0 - 40.0), (x1 + 60.0, part.1), (part.0, y1 + 40.0)] {
        d.step(format!("drag a part out to {out:?} and back"));
        d.move_to(part.0, part.1);
        d.press(MouseButton::Left);
        for (k, (x, y)) in (1..=10).map(|k| k as f32 / 10.0).map(|t| (part.0 + (out.0 - part.0) * t, part.1 + (out.1 - part.1) * t)).enumerate() {
            d.step(format!("drag out step {k} at {x},{y}"));
            d.move_to(x, y);
        }
        d.step("drag back");
        d.move_to(part.0, part.1);
        d.release(MouseButton::Left);
    }
    for (x, y) in [(col(1) + 30.0, row(1)), (col(4), row(3))] {
        d.step(format!("right click the song at {x},{y}"));
        d.click_at(x, y, MouseButton::Right);
        d.key(Key::Named("Escape"));
    }
    d.step("undo the song edits");
    for _ in 0..8 {
        d.cmd_key("z");
    }
}
