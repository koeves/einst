//! Standalone audio and MIDI settings ([re:0f7c8c], ev_c012d36c…,
//! ev_bc97f83f…; [re:47e42a], same evidence), on the original
//! [re:0f7c8c] / `MIDIOptions.skin`.
//!
//! Audio ([re:0f7c8c]): SampleRate, BufferSize,
//! InDevice and OutDevice popups (the Windows panel with the ASIO controls
//! is removed on the Mac). [re:b34f9e] lists the
//! device's rates; [re:1c91ca] 32, 64, 128, 256,
//! 512, 1024; the device popups list the delegate's devices. Any popup
//! change hands {rate, block, input, output} to the delegate and refreshes
//! everything ([re:0f7c8c]). The IOGroup tabs (INPUTS / OUTPUTS) fill
//! IOTable ([re:0f7c8c]): columns "Enabled" (50) and
//! "Description", one row per stereo pair, outputs ending with "All
//! outputs". Refresh re-reads the devices, Close (OK) closes, Cancel puts
//! the choices back as they were when the panel opened.
//!
//! MIDI ([re:47e42a],
//! [re:dda853]): InputTable with "Enable", "Clock" and "Description",
//! OutputTable with "Enable" and "Description"; Refresh, Sync to clock,
//! Cancel, Close. The v1 set's panels are authored in v1's dialog style
//! (`Global/AudioOptions.skin`, `Global/MIDIOptions.skin`).
//!
//! Port: the standalone (nih-plug) opens one input device, one output
//! device, one MIDI input and one MIDI output, chosen when audio starts.
//! The settings are kept in the options (`Standalone*`); closing a panel
//! after a change restarts the app's audio (the app relaunches with the
//! current document). The channel table shows the pair in use. "Sync to
//! MIDI clock" ([re:2f20d2]) makes the standalone follow the chosen
//! input's MIDI clock (einst-plugin `midiclock`).
//!
//! The device and port scans run on threads of their own: a device that
//! doesn't answer leaves the panel working, with a note in its table
//! (same as koeves/dreist#316).

use dreist_gui::app::{App, MouseKind, UiEvent};
use dreist_gui::paint::{Painter, RectF};
use dreist_gui::render::Renderer;
use dreist_gui::style::{HAlign, VAlign};
use dreist_gui::{Colour, Ctrl, Skin};

use crate::EditorError;
use crate::options::Options;

/// Buffer sizes offered [re:1c91ca].
pub const BUFFER_SIZES: [u32; 6] = [32, 64, 128, 256, 512, 1024];
pub const DEFAULT_BUFFER: u32 = 512;
/// The input popup's "no input" item (nih-plug connects no input then).
pub const NO_INPUT: &str = "None";

/// Devices the standalone can open, and its MIDI ports (`dreist-host`).
pub use dreist_host::devices::{AudioSetup, MidiSetup};

/// The standalone app's side ([re:0f7c8c]).
pub trait DeviceHost: Send + Sync {
    /// Devices, and the rates / channels of `output` and `input` ("" =
    /// the default output, no input).
    fn audio(&self, output: &str, input: &str) -> AudioSetup;
    fn midi(&self) -> MidiSetup;
    /// Restart audio with the stored settings, keeping the document.
    fn restart(&self, doc: &dreist_formats::Node, samples: Option<&std::path::Path>);
    /// Hold the performance power profile while playing (Linux), or not.
    fn power_hold(&self, _on: bool) {}
}

/// The stored choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub output: String,
    pub input: String,
    pub rate: u32,
    pub buffer: u32,
    pub midi_in: String,
    pub midi_out: String,
    /// v1's "Sync to MIDI clock" ([re:2f20d2], option
    /// `StandaloneSyncToMIDIClock`).
    pub sync_clock: bool,
}

impl Settings {
    pub fn load(o: &Options) -> Settings {
        Settings {
            output: o.string("StandaloneAudioOutput", ""),
            input: o.string("StandaloneAudioInput", ""),
            rate: o.int("StandaloneSampleRate", 0).max(0) as u32,
            buffer: o.int("StandaloneBufferSize", DEFAULT_BUFFER as i64).max(0) as u32,
            midi_in: o.string("StandaloneMidiInput", ""),
            midi_out: o.string("StandaloneMidiOutput", ""),
            sync_clock: o.bool("StandaloneSyncToMIDIClock", false),
        }
    }

    pub fn store(&self, o: &mut Options) {
        o.set("StandaloneAudioOutput", self.output.clone());
        o.set("StandaloneAudioInput", self.input.clone());
        o.set("StandaloneSampleRate", self.rate as i64);
        o.set("StandaloneBufferSize", self.buffer as i64);
        o.set("StandaloneMidiInput", self.midi_in.clone());
        o.set("StandaloneMidiOutput", self.midi_out.clone());
        o.set("StandaloneSyncToMIDIClock", self.sync_clock);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Audio,
    Midi,
}

const ROW: f32 = 18.0;
const HEADER: f32 = 20.0;
/// The tables draw in v1's table style, their boxes in the check style.
const LIST_STYLE: &str = "GlobalTableStyle";
const CHECK_STYLE: &str = "ModalCheckButtonStyle";
const CHECK_W: f32 = 50.0;
/// How long a scan runs before the table says that part isn't answering.
const SLOW_AFTER: std::time::Duration = std::time::Duration::from_secs(3);

/// A device or port scan running on its own thread.
struct Scan<T> {
    rx: std::sync::mpsc::Receiver<T>,
    since: std::time::Instant,
    /// The audio scan's (output, input).
    args: (String, String),
    /// Past `slow_after` (the note says so).
    slow: bool,
}

impl<T: Send + 'static> Scan<T> {
    fn start(args: (String, String), f: impl FnOnce() -> T + Send + 'static) -> Scan<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("device-scan".into()).spawn(move || {
            let _ = tx.send(f());
        });
        Scan { rx, since: std::time::Instant::now(), args, slow: false }
    }
}

pub struct Devices {
    audio_overlay: Option<Vec<usize>>,
    midi_overlay: Option<Vec<usize>>,
    audio_slide: crate::modal::Slide,
    midi_slide: crate::modal::Slide,
    pub open: Option<Panel>,
    pub host: Option<std::sync::Arc<dyn DeviceHost>>,
    settings: Settings,
    /// Settings when the panel opened (a change restarts audio on Close).
    opened_with: Settings,
    audio: AudioSetup,
    midi: MidiSetup,
    /// IOGroup: 0 inputs, 1 outputs.
    io_tab: usize,
    /// Close after a change: the editor asks the host to restart.
    pub restart_requested: bool,
    audio_scan: Option<Scan<AudioSetup>>,
    midi_scan: Option<Scan<MidiSetup>>,
    /// Another output was picked: check the rate once its scan is in.
    recheck_rate: bool,
    slow_after: std::time::Duration,
}

impl Devices {
    pub fn build(skin: &mut Skin, root: &mut Ctrl) -> Result<Devices, EditorError> {
        let prep = |root: &mut Ctrl, op: &Option<Vec<usize>>, tables: &[&str]| {
            let Some(op) = op else { return };
            let mut o = &mut *root;
            for &i in op {
                o = &mut o.children[i];
            }
            // The Windows panel and the
            // template CheckBox are removed.
            for n in ["WinSettingPanel", "CheckBox"] {
                if let Some(c) = o.find_mut(n) {
                    c.visible = false;
                    c.enabled = false;
                }
            }
            for t in tables {
                if let Some(c) = o.find_mut(t) {
                    c.overload = format!("DeviceTable:{t}");
                    c.children.clear();
                }
            }
        };
        let audio_overlay = crate::modal::overlay(skin, root, "AudioOptions.skin", "AudioOptionsOverlay")?;
        prep(root, &audio_overlay, &["IOTable"]);
        let midi_overlay = crate::modal::overlay(skin, root, "MIDIOptions.skin", "MIDIOptionsOverlay")?;
        prep(root, &midi_overlay, &["InputTable", "OutputTable"]);
        let settings = Settings::load(&Options::load());
        Ok(Devices {
            audio_overlay,
            midi_overlay,
            audio_slide: Default::default(),
            midi_slide: Default::default(),
            open: None,
            host: None,
            opened_with: settings.clone(),
            settings,
            audio: AudioSetup::default(),
            midi: MidiSetup::default(),
            io_tab: 0,
            restart_requested: false,
            ..Devices::idle()
        })
    }

    /// No panels, no host, nothing scanned.
    fn idle() -> Devices {
        Devices {
            audio_overlay: None,
            midi_overlay: None,
            audio_slide: Default::default(),
            midi_slide: Default::default(),
            open: None,
            host: None,
            settings: Settings::load(&Options::default()),
            opened_with: Settings::load(&Options::default()),
            audio: AudioSetup::default(),
            midi: MidiSetup::default(),
            io_tab: 0,
            restart_requested: false,
            audio_scan: None,
            midi_scan: None,
            recheck_rate: false,
            slow_after: SLOW_AFTER,
        }
    }

    /// Open a panel (the standalone's Audio / MIDI settings menu items).
    pub fn show(&mut self, p: Panel) {
        // A skin set without the panel (the v1 set has no audio / MIDI
        // settings skins yet): nothing opens.
        if self.overlay(p).is_none() {
            return;
        }
        self.settings = Settings::load(&Options::load());
        self.opened_with = self.settings.clone();
        self.open = Some(p);
        self.refresh();
    }

    /// Refresh: re-read the devices, on threads of their own (a scan of
    /// the same thing still running is left to finish).
    fn refresh(&mut self) {
        let Some(h) = self.host.clone() else { return };
        let input = if self.settings.input == NO_INPUT { String::new() } else { self.settings.input.clone() };
        let args = (self.settings.output.clone(), input);
        if self.audio_scan.as_ref().is_none_or(|s| s.args != args) {
            let h = h.clone();
            let (o, i) = args.clone();
            self.audio_scan = Some(Scan::start(args, move || h.audio(&o, &i)));
        }
        if self.midi_scan.is_none() {
            self.midi_scan = Some(Scan::start(Default::default(), move || h.midi()));
        }
    }

    /// The MIDI ports last scanned.
    pub fn midi_ports(&self) -> &MidiSetup {
        &self.midi
    }

    /// A scan is still running.
    pub fn scanning(&self) -> bool {
        self.audio_scan.is_some() || self.midi_scan.is_some()
    }

    /// Take finished scans (each frame); whether the panels need a repaint.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(s) = &mut self.audio_scan {
            if let Ok(a) = s.rx.try_recv() {
                self.audio = a;
                self.audio_scan = None;
                if std::mem::take(&mut self.recheck_rate) && !self.audio.rates.contains(&self.settings.rate) {
                    self.settings.rate = 0;
                    self.changed();
                }
                changed = true;
            } else if !s.slow && s.since.elapsed() >= self.slow_after {
                s.slow = true;
                changed = true;
            }
        }
        if let Some(s) = &mut self.midi_scan {
            if let Ok(m) = s.rx.try_recv() {
                self.midi = m;
                self.midi_scan = None;
                changed = true;
            } else if !s.slow && s.since.elapsed() >= self.slow_after {
                s.slow = true;
                changed = true;
            }
        }
        changed
    }

    /// The note `table` shows under its rows while its scan runs.
    fn status(&self, table: &str) -> Option<String> {
        let (slow, what) = match table {
            "IOTable" => (self.audio_scan.as_ref()?.slow, "audio devices"),
            "InputTable" | "OutputTable" => (self.midi_scan.as_ref()?.slow, "MIDI ports"),
            _ => return None,
        };
        Some(if slow { format!("The {what} are not answering") } else { format!("Scanning {what}...") })
    }

    /// The shown panel's overlay (repainted when a scan comes in).
    pub fn shown_overlay(&self) -> Option<Vec<usize>> {
        self.open.and_then(|p| self.overlay(p)).cloned()
    }

    /// Pick output `name`: its own rate unless it offers the chosen one
    /// (checked when its scan is in).
    fn set_output(&mut self, name: String) {
        self.settings.output = name;
        self.recheck_rate = true;
        self.refresh();
    }

    /// Whether the skin set has panel `p`.
    #[cfg(test)]
    pub fn available(&self, p: Panel) -> bool {
        self.overlay(p).is_some()
    }

    /// The panel's path (tests).
    #[cfg(test)]
    pub fn overlay_path(&self, p: Panel) -> Option<Vec<usize>> {
        self.overlay(p).cloned()
    }

    /// The stored choices being edited (tests).
    #[cfg(test)]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn overlay(&self, p: Panel) -> Option<&Vec<usize>> {
        match p {
            Panel::Audio => self.audio_overlay.as_ref(),
            Panel::Midi => self.midi_overlay.as_ref(),
        }
    }

    fn mine(&self, path: &[usize]) -> bool {
        self.open.and_then(|p| self.overlay(p)).is_some_and(|o| path.starts_with(o))
    }

    fn output_name(&self) -> String {
        if self.settings.output.is_empty() { self.audio.default_output.clone() } else { self.settings.output.clone() }
    }

    fn rate(&self) -> u32 {
        if self.settings.rate == 0 { self.audio.default_rate } else { self.settings.rate }
    }

    pub fn sync(&mut self, app: &mut App) {
        let audio = self.audio_overlay.clone().map(|p| self.audio_slide.sync(app, &p, self.open == Some(Panel::Audio))).unwrap_or(false);
        let midi = self.midi_overlay.clone().map(|p| self.midi_slide.sync(app, &p, self.open == Some(Panel::Midi))).unwrap_or(false);
        let (out, rate, s) = (self.output_name(), self.rate(), self.settings.clone());
        let tab = self.io_tab;
        let sync_clock = s.sync_clock;
        if let Some(o) = self.audio_overlay.clone().and_then(|p| app.ctrl_mut(&p)) {
            o.visible = audio;
            for (name, text) in [
                ("SampleRate", if rate > 0 { rate.to_string() } else { String::new() }),
                ("BufferSize", s.buffer.to_string()),
                ("InDevice", if s.input.is_empty() { NO_INPUT.to_string() } else { s.input.clone() }),
                ("OutDevice", if out.is_empty() && self.audio_scan.is_some() { "Scanning...".to_string() } else { out }),
            ] {
                if let Some(c) = o.find_mut(name) {
                    c.text = text;
                }
            }
            if let Some(g) = o.find_mut("IOGroup") {
                for (i, b) in g.children.iter_mut().enumerate() {
                    b.on = i == tab;
                }
            }
        }
        if let Some(o) = self.midi_overlay.clone().and_then(|p| app.ctrl_mut(&p)) {
            o.visible = midi;
            if let Some(b) = o.find_mut("Sync") {
                b.on = sync_clock;
            }
        }
    }

    fn popup_items(&self, name: &str) -> Vec<String> {
        match name {
            "SampleRate" => self.audio.rates.iter().map(u32::to_string).collect(),
            "BufferSize" => BUFFER_SIZES.iter().map(u32::to_string).collect(),
            "InDevice" => std::iter::once(NO_INPUT.to_string()).chain(self.audio.inputs.iter().cloned()).collect(),
            "OutDevice" => self.audio.outputs.clone(),
            _ => Vec::new(),
        }
    }

    fn close(&mut self) {
        self.open = None;
        if self.settings != self.opened_with {
            self.restart_requested = true;
        }
    }

    /// Cancel: the choices as they were when the panel opened.
    fn cancel(&mut self) {
        if self.settings != self.opened_with {
            self.settings = self.opened_with.clone();
            self.changed();
        }
        self.open = None;
    }

    fn changed(&mut self) {
        let mut o = Options::load();
        self.settings.store(&mut o);
        if !cfg!(test) {
            o.save();
        }
    }

    /// The table rows: (checked, clock, description).
    fn rows(&self, table: &str) -> Vec<(bool, Option<bool>, String)> {
        match table {
            "IOTable" => {
                let n = if self.io_tab == 0 { if self.settings.input.is_empty() || self.settings.input == NO_INPUT { 0 } else { self.audio.in_channels } } else { self.audio.out_channels };
                let kind = if self.io_tab == 0 { "Input" } else { "Output" };
                let mut v: Vec<(bool, Option<bool>, String)> = (0..n / 2).map(|k| (k == 0, None, format!("{kind} {} / {}", 2 * k + 1, 2 * k + 2))).collect();
                if self.io_tab == 1 && !v.is_empty() {
                    v.push((false, None, "All outputs".into()));
                }
                v
            }
            // The clock column: the input the clock comes from while
            // syncing.
            "InputTable" => self.midi.inputs.iter().map(|d| (*d == self.settings.midi_in, Some(self.settings.sync_clock && *d == self.settings.midi_in), d.clone())).collect(),
            "OutputTable" => self.midi.outputs.iter().map(|d| (*d == self.settings.midi_out, None, d.clone())).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether the event was the panel's (the panels are modal).
    pub fn handle(&mut self, app: &mut App, ev: &UiEvent) -> bool {
        if self.open.is_none() {
            return false;
        }
        match ev {
            UiEvent::Clicked { path, name, .. } if self.mine(path) => {
                let parent = app.ctrl(&path[..path.len() - 1]).map(|c| c.name.clone()).unwrap_or_default();
                match (parent.as_str(), name.as_str()) {
                    ("IOGroup", _) => self.io_tab = *path.last().unwrap_or(&0),
                    (_, "Close") => self.close(),
                    (_, "Cancel") => self.cancel(),
                    (_, "Refresh") => self.refresh(),
                    (_, "Sync") => {
                        self.settings.sync_clock = !self.settings.sync_clock;
                        self.changed();
                    }
                    (_, n @ ("SampleRate" | "BufferSize" | "InDevice" | "OutDevice")) => {
                        let items = self.popup_items(n);
                        if !items.is_empty() {
                            app.open_menu(path, items, None);
                        }
                    }
                    _ => {}
                }
                true
            }
            UiEvent::MenuSelected { anchor, name, index } if self.mine(anchor) => {
                let item = self.popup_items(name).get(*index).cloned().unwrap_or_default();
                match name.as_str() {
                    "SampleRate" => self.settings.rate = item.parse().unwrap_or(0),
                    "BufferSize" => self.settings.buffer = item.parse().unwrap_or(DEFAULT_BUFFER),
                    "InDevice" => self.settings.input = if item == NO_INPUT { String::new() } else { item },
                    // Another device: its own rate unless it offers the chosen one.
                    "OutDevice" => self.set_output(item),
                    _ => return true,
                }
                self.refresh();
                self.changed();
                true
            }
            UiEvent::Mouse { overload, kind: MouseKind::Down, x, y, .. } if overload.starts_with("DeviceTable:") => {
                let table = &overload["DeviceTable:".len()..];
                if *y >= HEADER && *x < CHECK_W {
                    let i = ((*y - HEADER) / ROW) as usize;
                    // One MIDI device each way: a click picks it, a click on
                    // the checked one turns it off.
                    let pick = |cur: &mut String, list: &[String]| {
                        if let Some(d) = list.get(i) {
                            *cur = if cur == d { String::new() } else { d.clone() };
                        }
                    };
                    match table {
                        "InputTable" => pick(&mut self.settings.midi_in, &self.midi.inputs.clone()),
                        "OutputTable" => pick(&mut self.settings.midi_out, &self.midi.outputs.clone()),
                        _ => return true,
                    }
                    self.changed();
                }
                true
            }
            UiEvent::Mouse { path, .. } | UiEvent::Wheel { path, .. } | UiEvent::ValueChanged { path, .. } | UiEvent::Pressed { path, .. } | UiEvent::RightClicked { path, .. } => self.mine(path),
            _ => false,
        }
    }

    pub fn draw(&self, r: &Renderer, p: &mut Painter, c: &Ctrl) -> bool {
        let Some(table) = c.overload.strip_prefix("DeviceTable:") else { return false };
        let s = r.styles;
        let (w, h) = (c.rect.w as f32, c.rect.h as f32);
        let font = s.font(LIST_STYLE);
        let text = s.colour(LIST_STYLE, "colText", Colour::BLACK);
        let (row, alt) = (s.colour(LIST_STYLE, "colRow", Colour::TRANSPARENT), s.colour(LIST_STYLE, "colRowAlt", Colour::TRANSPARENT));
        let border = s.colour(LIST_STYLE, "colBorder", Colour::BLACK);
        p.fill_rect(RectF::new(0.0, 0.0, w, h), s.colour(LIST_STYLE, "colFill", Colour::TRANSPARENT));
        let cols: Vec<(&str, f32, f32)> = match table {
            "InputTable" => vec![("Enable", 0.0, CHECK_W), ("Clock", CHECK_W, CHECK_W), ("Description", 2.0 * CHECK_W, w - 2.0 * CHECK_W)],
            "IOTable" => vec![("Enabled", 0.0, CHECK_W), ("Description", CHECK_W, w - CHECK_W)],
            _ => vec![("Enable", 0.0, CHECK_W), ("Description", CHECK_W, w - CHECK_W)],
        };
        let hfill = s.colour(LIST_STYLE, "colHeaderFill", Colour::TRANSPARENT);
        let htext = s.colour(LIST_STYLE, "colHeaderText", text);
        let hdiv = s.colour(LIST_STYLE, "colHeaderDivider", border);
        p.fill_rect(RectF::new(0.0, 0.0, w, HEADER), hfill);
        p.fill_rect(RectF::new(0.0, HEADER - 1.0, w, 1.0), hdiv);
        for (title, x, cw) in &cols {
            p.text(RectF::new(x + 4.0, 0.0, cw - 8.0, HEADER), title, htext, &font, HAlign::Left, VAlign::Center);
            p.fill_rect(RectF::new(x + cw - 1.0, 0.0, 1.0, h), s.colour(LIST_STYLE, "colColumnDivider", hdiv));
        }
        // [re:0f7c8c] boxes, 16 × 16 at (17, 2) in the cell.
        let (cfill, cborder, tick) = (s.colour(CHECK_STYLE, "colFill", Colour::WHITE), s.colour(CHECK_STYLE, "colBorder", Colour::BLACK), s.colour(CHECK_STYLE, "colTick", Colour::BLACK));
        let check = |p: &mut Painter, x: f32, y: f32, on: bool, enabled: bool| {
            let a = if enabled { 1.0 } else { 0.35 };
            let r = RectF::new(x + 17.0, y + 1.0, 16.0, 16.0);
            p.fill_rect(r, cfill.with_alpha(cfill.f_alpha() * a));
            p.stroke_rect(r.inset(0.5), cborder.with_alpha(cborder.f_alpha() * a), 1.0);
            if on {
                p.fill_rect(RectF::new(r.x + 4.0, r.y + 4.0, 8.0, 8.0), tick.with_alpha(tick.f_alpha() * a));
            }
        };
        let rows = self.rows(table);
        for (k, (on, clock, desc)) in rows.iter().enumerate() {
            let y = HEADER + k as f32 * ROW;
            if y > h {
                break;
            }
            p.fill_rect(RectF::new(0.0, y, w, ROW), if k % 2 == 1 { alt } else { row });
            check(p, 0.0, y, *on, table != "IOTable");
            if let Some(cl) = clock {
                check(p, CHECK_W, y, *cl, false);
            }
            let (_, x, cw) = cols[cols.len() - 1];
            p.text(RectF::new(x + 4.0, y, cw - 8.0, ROW), desc, text, &font, HAlign::Left, VAlign::Center);
        }
        // The scan's note under the rows (no check box).
        if let Some(note) = self.status(table) {
            let y = HEADER + rows.len() as f32 * ROW;
            if y < h {
                p.text(RectF::new(CHECK_W + 4.0, y, w - CHECK_W - 8.0, ROW), &note, text, &font, HAlign::Left, VAlign::Center);
            }
        }
        p.stroke_rect(RectF::new(0.5, 0.5, w - 1.0, h - 1.0), border, 1.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;
    impl DeviceHost for Fake {
        fn audio(&self, output: &str, _input: &str) -> AudioSetup {
            let rates = if output == "B" { vec![48000, 96000] } else { vec![44100, 48000] };
            AudioSetup { outputs: vec!["A".into(), "B".into()], inputs: vec!["Mic".into()], default_output: "A".into(), default_rate: rates[0], rates, out_channels: 4, in_channels: 2 }
        }
        fn midi(&self) -> MidiSetup {
            MidiSetup { inputs: vec!["Pads".into(), "Keys".into()], outputs: vec!["Synth".into()] }
        }
        fn restart(&self, _: &dreist_formats::Node, _: Option<&std::path::Path>) {}
    }

    #[test]
    fn rows_and_choices() {
        crate::app::test_setup();
        let mut d = Devices {
            audio_overlay: None,
            midi_overlay: None,
            audio_slide: Default::default(),
            midi_slide: Default::default(),
            open: None,
            host: Some(std::sync::Arc::new(Fake)),
            settings: Settings::load(&Options::default()),
            opened_with: Settings::load(&Options::default()),
            audio: Default::default(),
            midi: Default::default(),
            io_tab: 1,
            restart_requested: false,
            ..Devices::idle()
        };
        d.open = Some(Panel::Audio);
        d.refresh();
        settle(&mut d);
        assert_eq!(d.output_name(), "A");
        assert_eq!(d.rate(), 44100);
        assert_eq!(d.rows("IOTable").iter().map(|r| r.2.as_str()).collect::<Vec<_>>(), ["Output 1 / 2", "Output 3 / 4", "All outputs"]);
        d.settings.midi_in = "Keys".into();
        assert_eq!(d.rows("InputTable").iter().map(|r| r.0).collect::<Vec<_>>(), [false, true]);
        assert_eq!(d.popup_items("InDevice"), [NO_INPUT, "Mic"]);
        // A change asks for a restart on Close.
        d.close();
        assert!(d.restart_requested);
    }

    /// Poll until both scans are in (at most 5 s).
    fn settle(d: &mut Devices) {
        let t = std::time::Instant::now();
        while d.scanning() && t.elapsed() < std::time::Duration::from_secs(5) {
            d.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!d.scanning(), "the scans finished");
    }

    /// A host whose scans wait until the test lets them go (a device that
    /// doesn't answer, koeves/dreist#316).
    struct Stuck {
        audio: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
        midi: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    }
    impl DeviceHost for Stuck {
        fn audio(&self, o: &str, i: &str) -> AudioSetup {
            let _ = self.audio.lock().unwrap().recv();
            Fake.audio(o, i)
        }
        fn midi(&self) -> MidiSetup {
            let _ = self.midi.lock().unwrap().recv();
            Fake.midi()
        }
        fn restart(&self, _: &dreist_formats::Node, _: Option<&std::path::Path>) {}
    }

    /// A device scan that doesn't return leaves the panel working: the
    /// refresh returns at once, the table says it is scanning, then which
    /// part doesn't answer, and fills in when the scan comes back.
    #[test]
    fn a_stuck_device_scan_does_not_block() {
        crate::app::test_setup();
        let (go_audio, audio) = std::sync::mpsc::channel();
        let (go_midi, midi) = std::sync::mpsc::channel();
        let mut d = Devices { host: Some(std::sync::Arc::new(Stuck { audio: audio.into(), midi: midi.into() })), slow_after: std::time::Duration::from_millis(50), ..Devices::idle() };
        d.open = Some(Panel::Midi);
        let t = std::time::Instant::now();
        d.refresh();
        assert!(t.elapsed() < std::time::Duration::from_millis(200), "the refresh returns at once");
        assert!(d.scanning());
        assert_eq!(d.status("InputTable").as_deref(), Some("Scanning MIDI ports..."));
        assert_eq!(d.status("IOTable").as_deref(), Some("Scanning audio devices..."));
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!(d.poll(), "the note changes: repaint");
        assert_eq!(d.status("InputTable").as_deref(), Some("The MIDI ports are not answering"));
        assert_eq!(d.status("IOTable").as_deref(), Some("The audio devices are not answering"));
        // A Refresh while stuck starts no second scan of the same thing.
        d.refresh();
        assert_eq!(d.status("InputTable").as_deref(), Some("The MIDI ports are not answering"));
        go_midi.send(()).unwrap();
        let t = std::time::Instant::now();
        while d.midi.inputs.is_empty() && t.elapsed() < std::time::Duration::from_secs(5) {
            d.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(d.rows("InputTable").len(), 2, "the MIDI ports fill in");
        assert_eq!(d.status("InputTable"), None);
        assert_eq!(d.status("IOTable").as_deref(), Some("The audio devices are not answering"), "audio still waits");
        go_audio.send(()).unwrap();
        settle(&mut d);
        assert_eq!(d.output_name(), "A");
        assert_eq!(d.status("IOTable"), None);
    }

    /// Picking another output keeps the chosen rate only when the new
    /// device offers it, once its scan is in.
    #[test]
    fn another_output_checks_the_rate_when_its_scan_is_in() {
        crate::app::test_setup();
        let mut d = Devices { host: Some(std::sync::Arc::new(Fake)), ..Devices::idle() };
        d.open = Some(Panel::Audio);
        d.refresh();
        settle(&mut d);
        d.settings.rate = 44100;
        d.set_output("B".into());
        settle(&mut d);
        assert_eq!(d.settings.output, "B");
        assert_eq!(d.settings.rate, 0, "B offers no 44100");
        assert_eq!(d.rate(), 48000);
    }
}
