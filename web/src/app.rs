//! egui application: top transport bar + tabbed chord-chart / staff / tab views.

use std::cell::RefCell;
use std::rc::Rc;

use crate::audio::{AudioEngine, Parts, PRESETS};
use crate::cloud;
use crate::controls::{self, Icon, Look};
use crate::game;
use crate::library::{self, LibEntry, LibInbox};
use leadsheet::{self as parser, Song, TICKS_PER_BAR};
use crate::notation;
use egui::{Color32, RichText};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// Open the native file picker straight away (one-step, no rfd modal).
    #[wasm_bindgen(js_name = __openFile)]
    fn js_open_file();
    /// Take the picked file ({name, bytes}) if any, else null.
    #[wasm_bindgen(js_name = __takePicked)]
    fn js_take_picked() -> JsValue;
    /// Start the AudioRenderCapacity monitor on the shared context.
    #[wasm_bindgen(js_name = __startAudioCap)]
    fn js_start_audio_cap();
    /// Latest render load as JSON ({supported, avg, peak, underrun}).
    #[wasm_bindgen(js_name = __audioCapJson)]
    fn js_audio_cap_json() -> String;
    /// Tell the page whether we are playing (keeps the screen awake) and whether
    /// a song the user opened is loaded (an update must not reload over it).
    #[wasm_bindgen(js_name = __setAppState)]
    fn js_set_app_state(playing: bool, has_user_song: bool);
    #[wasm_bindgen(js_namespace = appSettings, js_name = load)]
    fn js_load_settings() -> String;
    #[wasm_bindgen(js_namespace = appSettings, js_name = save)]
    fn js_save_settings(s: &str);
    #[wasm_bindgen(js_namespace = appSettings, js_name = isLocal)]
    fn js_is_local() -> bool;
    #[wasm_bindgen(js_namespace = appSettings, js_name = setLocal)]
    fn js_set_local();
    /// 0: no such button (installed app), 1: off, 2: on.
    #[wasm_bindgen(js_name = __fullscreenState)]
    fn js_fullscreen_state() -> u8;
    #[wasm_bindgen(js_name = __toggleFullscreen)]
    fn js_toggle_fullscreen();
}

/// Running inside the Android app (android/), not a browser.
pub fn in_android_app() -> bool {
    js_sys::Reflect::has(&js_sys::global(), &JsValue::from_str("AndroidApp")).unwrap_or(false)
}

#[derive(PartialEq, Clone, Copy)]
enum View {
    Chart,
    Staff,
    Tab,
    Game,
}

type Inbox = Rc<RefCell<Option<(String, Vec<u8>)>>>;

pub struct App {
    song: Option<Song>,
    file_name: String,
    audio: Option<AudioEngine>,
    inbox: Inbox,
    view: View,
    tempo_factor: f32,
    parts: Parts,
    vol_master: f32,
    vol_melody: f32,
    vol_chords: f32,
    vol_strings: f32,
    vol_bass: f32,
    vol_drums: f32,
    show_chords: bool,
    /// Show the instrument + volume rows (folded by default to save vertical
    /// space on phones/tablets in landscape).
    show_settings: bool,
    /// Diagnostics: rolling main-thread frame times + whether the audio render
    /// monitor was started.
    frames_ms: Vec<f32>,
    audio_cap_started: bool,
    /// Cached diagnostics text (egui time, text) — rebuilt only a few times a
    /// second so the panel itself doesn't burn FPS.
    diag_cache: (f64, String),
    /// Cloud "space" config (Supabase URL + anon key + space key), carried by
    /// the QR/URL and persisted locally.
    cloud: cloud::Config,
    cloud_status: String,
    cloud_inbox: cloud::StatusInbox,
    cloud_loaded: bool,
    /// Set by the hashchange listener so a re-scan re-applies the config.
    cfg_dirty: Rc<std::cell::Cell<bool>>,
    /// Config from a `#c=` link, waiting for the user's consent: a link must
    /// never switch spaces (hence where « Envoyer » uploads) on its own.
    pending_cfg: Option<cloud::Config>,
    show_qr: bool,
    show_library: bool,
    library: Vec<LibEntry>,
    library_inbox: LibInbox,
    library_loaded: bool,
    /// Open the library once on first load if it has songs (landing page).
    library_autoshown: bool,
    library_search: String,
    library_sort_tempo: bool,
    /// (id, edit buffer) when renaming a library entry.
    renaming: Option<(f64, String)>,
    /// Raw bytes of the currently-loaded song (so it can be saved to the library).
    current_bytes: Option<Vec<u8>>,
    playing: bool,
    /// egui time of the last seek, to debounce rapid chord clicks.
    last_seek_t: f64,
    /// While > now, poll for a file picked via the native input.
    file_poll_until: f64,
    /// Play a one-bar drum count-in before the song starts (like BiaB).
    count_in: bool,
    error: Option<String>,
    /// Layout the style was last set up for (true = phone-sized screen).
    compact: Option<bool>,
    /// True once the user opened a song (i.e. it is not the bundled demo).
    user_song: bool,
    /// Last (playing, user_song) sent to the page.
    page_state: Option<(bool, bool)>,
    /// (id, title) of the library song waiting for a delete confirmation.
    confirm_delete: Option<(f64, String)>,
    /// Settings as last saved (see [`App::settings_string`]).
    saved_settings: String,
    /// The camera is open, looking for a share code.
    scanning: bool,
    /// First screen of the Android app: scan a share code, or stay local.
    welcome: bool,
    /// « Jeu » shows the chords to strum rather than the melody.
    game_chords: bool,
}

/// Bundled demo: an ORIGINAL royalty-free progression, generated by the encoder
/// (`cargo run -p leadsheet --example gen`). No copyrighted content.
const DEMO: &[u8] = include_bytes!("../demo.mgu");

impl App {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self {
            song: None,
            file_name: String::new(),
            audio: None,
            inbox: Rc::new(RefCell::new(None)),
            view: View::Chart,
            tempo_factor: 1.0,
            parts: Parts::default(),
            vol_master: 0.9,
            vol_melody: 1.0,
            vol_chords: 0.55, // piano comp sustains long — keep it supporting, melody on top
            vol_strings: 0.4,
            vol_bass: 0.9,
            vol_drums: 0.7,
            show_chords: true,
            show_settings: false,
            frames_ms: Vec::new(),
            audio_cap_started: false,
            diag_cache: (0.0, String::new()),
            cloud: cloud::Config::default(),
            cloud_status: String::new(),
            cloud_inbox: Rc::new(RefCell::new(None)),
            cloud_loaded: false,
            cfg_dirty: Rc::new(std::cell::Cell::new(false)),
            pending_cfg: None,
            show_qr: false,
            show_library: false,
            library: Vec::new(),
            library_inbox: Rc::new(RefCell::new(None)),
            library_loaded: false,
            library_autoshown: false,
            library_search: String::new(),
            library_sort_tempo: false,
            renaming: None,
            current_bytes: None,
            playing: false,
            last_seek_t: 0.0,
            file_poll_until: 0.0,
            count_in: false,
            error: None,
            compact: None,
            user_song: false,
            page_state: None,
            confirm_delete: None,
            saved_settings: String::new(),
            scanning: false,
            welcome: false,
            game_chords: false,
        };
        app.saved_settings = js_load_settings();
        app.apply_settings(&app.saved_settings.clone());
        // Load the bundled original demo so the app isn't empty on first run.
        if let Ok(s) = parser::parse(DEMO) {
            app.song = Some(s);
            app.file_name = "Démo libre (.MGU)".into();
            app.current_bytes = Some(DEMO.to_vec());
        }
        app
    }

    /// What is remembered between launches: view, count-in, tracks, instruments
    /// and volumes. Not the tempo, which belongs to a song.
    fn settings_string(&self) -> String {
        let p = &self.parts;
        let view = match self.view {
            View::Chart => 0,
            View::Staff => 1,
            View::Tab => 2,
            View::Game => if self.game_chords { 4 } else { 3 },
        };
        let flags = [self.show_chords, self.count_in, p.melody_on, p.chords_on, p.strings_on, p.bass_on, p.drums_on];
        let mut v = vec!["1".to_owned(), view.to_string()]; // format version first
        v.extend(flags.iter().map(|b| (*b as u8).to_string()));
        v.extend([p.melody_instr, p.chords_instr, p.strings_instr, p.bass_instr].iter().map(|i| i.to_string()));
        let volumes = [self.vol_master, self.vol_melody, self.vol_chords, self.vol_strings, self.vol_bass, self.vol_drums];
        v.extend(volumes.iter().map(|x| format!("{x:.3}")));
        v.join(" ")
    }

    /// Inverse of [`App::settings_string`]; anything unexpected is ignored.
    fn apply_settings(&mut self, s: &str) {
        let v: Vec<f32> = s.split(' ').filter_map(|x| x.parse().ok()).filter(|x: &f32| x.is_finite()).collect();
        if v.len() != 19 || v[0] != 1.0 {
            return;
        }
        let on = |i: usize| v[i] != 0.0;
        let instr = |i: usize| (v[i].max(0.0) as usize).min(PRESETS.len() - 1);
        let vol = |i: usize| v[i].clamp(0.0, 4.0); // +12 dB
        self.view = match v[1] as u8 {
            1 => View::Staff,
            2 => View::Tab,
            3 | 4 => View::Game,
            _ => View::Chart,
        };
        self.game_chords = v[1] == 4.0;
        (self.show_chords, self.count_in) = (on(2), on(3));
        self.parts = Parts {
            melody_on: on(4),
            chords_on: on(5),
            strings_on: on(6),
            bass_on: on(7),
            drums_on: on(8),
            melody_instr: instr(9),
            chords_instr: instr(10),
            strings_instr: instr(11),
            bass_instr: instr(12),
        };
        (self.vol_master, self.vol_melody, self.vol_chords) = (vol(13), vol(14), vol(15));
        (self.vol_strings, self.vol_bass, self.vol_drums) = (vol(16), vol(17), vol(18));
    }

    fn load_bytes(&mut self, name: String, bytes: Vec<u8>) {
        match parser::parse(&bytes) {
            Ok(s) => {
                self.song = Some(s);
                self.file_name = name;
                self.current_bytes = Some(bytes);
                self.user_song = true;
                self.show_library = false; // opened from there: show the song
                self.error = None;
                if let Some(a) = &mut self.audio {
                    a.stop();
                }
                self.playing = false;
                // Play at the file's own tempo: reset the speed factor to 100 %.
                self.tempo_factor = 1.0;
            }
            Err(e) => self.error = Some(format!("« {name} » : {e}")),
        }
    }

    /// Import dropped files: load the first into the view, save them all to the
    /// library (if available).
    fn import_files(&mut self, files: Vec<(String, Vec<u8>)>, ctx: &egui::Context) {
        let lib = library::available();
        for (i, (name, bytes)) in files.into_iter().enumerate() {
            if let Ok(song) = parser::parse(&bytes) {
                if lib {
                    let key = format!(
                        "{}{}",
                        parser::pitch_class_name(song.key_pc),
                        if song.key_minor { "m" } else { "" }
                    );
                    library::save_song(
                        name.clone(),
                        bytes.clone(),
                        song.title.clone(),
                        key,
                        song.tempo_bpm,
                        song.style.clone(),
                        self.library_inbox.clone(),
                        ctx.clone(),
                    );
                }
                if i == 0 {
                    self.load_bytes(name, bytes);
                }
            } else {
                self.error = Some(format!("« {name} » n'est pas un fichier Band-in-a-Box ou MIDI lisible."));
            }
        }
    }

    fn ensure_audio(&mut self) {
        if self.audio.is_none() {
            self.audio = AudioEngine::new();
            if self.audio.is_none() {
                self.error = Some("Web Audio indisponible dans ce navigateur.".into());
            }
        }
    }

    /// A human-readable diagnostics report: main-thread frame timing, live audio
    /// nodes, and Chrome's audio render load (CPU headroom + underrun/glitches).
    fn diag_report(&self) -> String {
        let n = self.frames_ms.len();
        let (avg, max, p95, slow) = if n > 0 {
            let mut v = self.frames_ms.clone();
            let sum: f32 = v.iter().sum();
            let max = v.iter().cloned().fold(0.0_f32, f32::max);
            let slow = v.iter().filter(|&&x| x > 20.0).count() * 100 / n;
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            (sum / n as f32, max, v[(n * 95 / 100).min(n - 1)], slow)
        } else {
            (0.0, 0.0, 0.0, 0)
        };
        let fps = if avg > 0.0 { 1000.0 / avg } else { 0.0 };
        let mut s = format!(
            "— Rendu (thread principal) —\nFPS ~{fps:.0} · frame moy {avg:.1} ms · p95 {p95:.1} ms · max {max:.1} ms · frames >20 ms : {slow}%\n"
        );
        if let Some(a) = &self.audio {
            let st = a.stats();
            s.push_str(&format!(
                "\n— Audio —\nvoix actives {} · notes en file {} · latence base {:.1} ms · {} Hz\n",
                st.voices, st.pending, st.base_latency * 1000.0, st.sample_rate as u32
            ));
        }
        if let Ok(v) = js_sys::JSON::parse(&js_audio_cap_json()) {
            let supported = js_sys::Reflect::get(&v, &"supported".into())
                .ok()
                .and_then(|x| x.as_bool())
                .unwrap_or(false);
            let g = |k: &str| {
                js_sys::Reflect::get(&v, &JsValue::from_str(k))
                    .ok()
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0)
            };
            if supported {
                s.push_str(&format!(
                    "\n— Charge du rendu AUDIO (Chrome) —\nmoyenne {:.0}% · pic {:.0}% · CPU audio dispo ~{:.0}% · UNDERRUN {:.2}% (0 = aucun glitch)\n",
                    g("avg") * 100.0,
                    g("peak") * 100.0,
                    (1.0 - g("peak")) * 100.0,
                    g("underrun") * 100.0
                ));
            } else {
                s.push_str("\n— Charge du rendu AUDIO —\nnon exposée par ce navigateur (Chrome/Edge requis).\n");
            }
        }
        s
    }

    /// Restore instruments, active parts and volumes to their defaults.
    fn reset_sound(&mut self) {
        self.parts = Parts::default();
        self.vol_master = 0.9;
        self.vol_melody = 1.0;
        self.vol_chords = 0.55;
        self.vol_strings = 0.4;
        self.vol_bass = 0.9;
        self.vol_drums = 0.7;
        self.apply_volumes();
        self.reschedule_keep_pos();
    }

    fn apply_volumes(&self) {
        if let Some(a) = &self.audio {
            a.set_master_gain(self.vol_master);
            a.set_part_gains(self.vol_melody, self.vol_chords, self.vol_strings, self.vol_bass, self.vol_drums);
        }
    }

    fn play(&mut self) {
        self.ensure_audio();
        self.apply_volumes();
        let factor = self.tempo_factor;
        let parts = self.parts;
        let count_in = self.count_in;
        if let (Some(a), Some(song)) = (&mut self.audio, &self.song) {
            if !a.is_scheduled() {
                a.schedule(song, factor, &parts, 0, count_in);
            }
            a.resume();
            self.playing = true;
        }
    }

    fn pause(&mut self) {
        if let Some(a) = &self.audio {
            a.suspend();
        }
        self.playing = false;
    }

    fn stop(&mut self) {
        if let Some(a) = &mut self.audio {
            a.stop();
        }
        self.playing = false;
    }

    /// Seek to a tick and start playing from there (chord-chart click).
    fn seek_to_tick(&mut self, tick: u32) {
        self.ensure_audio();
        self.apply_volumes();
        let factor = self.tempo_factor;
        let parts = self.parts;
        // Starting from silence honours the count-in (time to get the hands on
        // the neck); jumping around while it plays stays immediate.
        let count_in = self.count_in && !self.playing;
        if let (Some(a), Some(song)) = (&mut self.audio, &self.song) {
            a.schedule(song, factor, &parts, tick, count_in);
            a.resume();
            self.playing = true;
        }
    }

    /// Ask before switching to the space carried by a link / QR code.
    fn confirm_space(&mut self, ctx: &egui::Context) {
        let Some(c) = self.pending_cfg.clone() else { return };
        let mut answer = None;
        egui::Window::new("☁ Rejoindre cet espace partagé ?")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(300.0);
                ui.heading("☁ Rejoindre cet espace partagé ?");
                ui.label("Ce lien connecte l'application à :");
                ui.label(RichText::new(&c.url).strong());
                ui.add_space(4.0);
                ui.label("Ses morceaux seront ajoutés à ta bibliothèque, et « Envoyer » y enverra les tiens.");
                if self.cloud.is_set() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Il remplacera ton espace actuel : {}", self.cloud.url))
                            .color(Color32::from_rgb(225, 70, 55)),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Annuler").clicked() {
                        answer = Some(false);
                    }
                    if ui.button("Rejoindre").clicked() {
                        answer = Some(true);
                    }
                });
            });
        if let Some(join) = answer {
            self.pending_cfg = None;
            if join {
                self.cloud = c.clone();
                cloud::save_config(&c);
                cloud::sync_pull(c, self.cloud_inbox.clone(), self.library_inbox.clone(), ctx.clone());
            }
        }
    }

    /// Top of the screen: what is being played, and the beat.
    fn header(&mut self, ui: &mut egui::Ui, current_tick: u32, compact: bool, menu: bool) {
        let h = if compact { 44.0 } else { 54.0 };
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.horizontal(|ui| {
            if menu
                && controls::icon_button(ui, egui::vec2(h, h), Icon::Menu, Look::Plain)
                    .on_hover_text("Morceaux")
                    .clicked()
            {
                self.show_library = !self.show_library;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                const BEATS: u32 = 4;
                let beat = (current_tick / (TICKS_PER_BAR / BEATS)) % BEATS;
                controls::beats(ui, if compact { 27.0 } else { 40.0 }, BEATS, beat, self.playing);
                let full = js_fullscreen_state();
                if full > 0 && ui.ctx().screen_rect().width() >= 560.0 {
                    let (icon, tip) = if full == 2 { (Icon::Shrink, "Quitter le plein écran") } else { (Icon::Expand, "Plein écran") };
                    if controls::icon_button(ui, egui::vec2(h, h), icon, Look::Plain).on_hover_text(tip).clicked() {
                        js_toggle_fullscreen();
                    }
                }
                let (title, meta) = match &self.song {
                    Some(s) => {
                        let title = if s.title.is_empty() { "(sans titre)" } else { &s.title };
                        let mut meta = format!(
                            "{}{}",
                            parser::pitch_class_name(s.key_pc),
                            if s.key_minor { " mineur" } else { " majeur" },
                        );
                        if s.form_bars > 0 {
                            meta.push_str(&format!(" · {} mes.", s.form_bars));
                            if s.choruses > 1 {
                                meta.push_str(&format!(" ×{}", s.choruses));
                            }
                        }
                        if !s.style.is_empty() {
                            meta.push_str(&format!(" · {}", s.style));
                        }
                        (title, meta)
                    }
                    None => ("Aucun morceau", String::new()),
                };
                controls::title_block(ui, h, title, &meta);
            });
        });
    }

    /// The views, plus the fingerings that can go with any of them.
    fn destinations(&mut self, ui: &mut egui::Ui, size: egui::Vec2, labels: bool) {
        for (view, icon, label) in [
            (View::Chart, Icon::Chart, "Grille"),
            (View::Staff, Icon::Staff, "Partition"),
            (View::Tab, Icon::Tab, "Tablature"),
            (View::Game, Icon::Game, "Jeu"),
        ] {
            if controls::destination(ui, size, icon, label, self.view == view, labels) {
                self.view = view;
            }
        }
        if controls::destination(ui, size, Icon::Fingers, "Doigtés", self.show_chords, labels) {
            self.show_chords = !self.show_chords;
        }
    }

    /// Bottom of the screen, under the thumbs: everything needed while playing.
    /// Returns the tick to jump to when the position bar was used.
    fn transport(&mut self, ui: &mut egui::Ui, current_tick: u32, compact: bool) -> Option<u32> {
        let h = if compact { 48.0 } else { 56.0 };
        ui.spacing_mut().item_spacing = egui::vec2(if compact { 8.0 } else { 12.0 }, 4.0);
        let mut seek = None;
        if let Some(s) = &self.song {
            let total = performance_ticks(s);
            let bpm = (s.tempo_bpm as f32 * self.tempo_factor).max(1.0) as f64;
            let clock = |tick: u32| {
                let secs = (tick as f64 * 60.0 / (leadsheet::PPQ as f64 * bpm)) as u32;
                format!("{}:{:02}", secs / 60, secs % 60)
            };
            let frac = current_tick as f32 / total as f32;
            seek = controls::progress(ui, frac, &clock(current_tick.min(total)), &clock(total))
                .map(|f| (f * total as f32) as u32);
        }

        // Phones: the volume gets its own line, everything else fits on one.
        let narrow = ui.available_width() < 560.0;
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let square = egui::Vec2::splat(h);
            let value_w = if compact { 62.0 } else { 88.0 };
            let play_w = if narrow {
                (ui.available_width() - 4.0 * h - value_w - 5.0 * gap).clamp(h, 200.0)
            } else {
                120.0
            };
            ui.add_enabled_ui(self.song.is_some(), |ui| {
                if controls::icon_button(ui, square, Icon::Start, Look::Tonal)
                    .on_hover_text("Arrêter et revenir au début")
                    .clicked()
                {
                    self.stop();
                }
                let icon = if self.playing { Icon::Pause } else { Icon::Play };
                if controls::icon_button(ui, egui::vec2(play_w, h), icon, Look::Primary)
                    .on_hover_text("Lecture / pause (espace)")
                    .clicked()
                {
                    if self.playing {
                        self.pause();
                    } else {
                        self.play();
                    }
                }
            });

            // Tempo in steps: a slider can't be aimed with a finger. Tapping the
            // value goes back to 100 %.
            let pct = (self.tempo_factor * 100.0).round();
            let mut new_pct = pct;
            if controls::icon_button(ui, square, Icon::Minus, Look::Tonal).on_hover_text("Ralentir de 5 %").clicked() {
                new_pct = pct - 5.0;
            }
            let bpm = self.song.as_ref().map_or(0.0, |s| s.tempo_bpm as f32 * self.tempo_factor);
            if controls::value_button(ui, egui::vec2(value_w, h), &format!("{pct:.0} %"), &format!("{bpm:.0} BPM"))
                .on_hover_text("Tempo : toucher pour revenir à 100 %")
                .clicked()
            {
                new_pct = 100.0;
            }
            if controls::icon_button(ui, square, Icon::Plus, Look::Tonal).on_hover_text("Accélérer de 5 %").clicked() {
                new_pct = pct + 5.0;
            }
            let new_pct = new_pct.clamp(25.0, 200.0);
            if new_pct != pct {
                self.tempo_factor = new_pct / 100.0;
                self.reschedule_keep_pos();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if controls::icon_button(ui, square, Icon::Mixer, if self.show_settings { Look::Primary } else { Look::Tonal })
                    .on_hover_text("Décompte, instruments et volumes")
                    .clicked()
                {
                    self.show_settings = !self.show_settings;
                }
                if !narrow && controls::volume(ui, h, &mut self.vol_master) {
                    self.apply_volumes();
                }
            });
        });
        if narrow && controls::volume(ui, 38.0, &mut self.vol_master) {
            self.apply_volumes();
        }
        seek
    }

    /// Ask before deleting a library song.
    /// Look for a share code while the camera is open.
    fn scan(&mut self, ctx: &egui::Context) {
        if !self.scanning {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        match cloud::scan_poll() {
            cloud::Scan::Searching => {}
            cloud::Scan::Closed => self.scanning = false,
            cloud::Scan::Found(c) => {
                self.scanning = false;
                self.welcome = false;
                if self.cloud.is_set() && c != self.cloud {
                    self.pending_cfg = Some(c); // ask before leaving a space
                    return;
                }
                cloud::save_config(&c);
                self.cloud = c.clone();
                self.show_library = true;
                self.cloud_status = "Récupération des morceaux…".into();
                cloud::sync_pull(c, self.cloud_inbox.clone(), self.library_inbox.clone(), ctx.clone());
            }
        }
    }

    /// First screen of the Android app. Drawn over everything else.
    fn welcome_screen(&mut self, ctx: &egui::Context) {
        if !self.welcome {
            return;
        }
        let screen = ctx.screen_rect();
        let pal = controls::palette(ctx);
        let w = (screen.width() - 48.0).min(440.0);
        egui::Area::new(egui::Id::new("welcome"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.allocate_response(screen.size(), egui::Sense::click_and_drag()); // nothing below reacts
                ui.painter().rect_filled(screen, 0.0, pal.surface);
                let r = egui::Rect::from_center_size(screen.center(), egui::vec2(w, 320.0));
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Center)));
                ui.label(RichText::new("D'où viennent les morceaux ?").size(24.0));
                ui.add_space(20.0);
                let button = |ui: &mut egui::Ui, text: &str, help: &str, bg, fg| {
                    let b = egui::Button::new(RichText::new(text).size(18.0).color(fg)).fill(bg).rounding(28.0);
                    let clicked = ui.add_sized([w, 56.0], b).clicked();
                    ui.label(RichText::new(help).size(14.0).color(pal.muted));
                    ui.add_space(20.0);
                    clicked
                };
                if button(&mut ui, "Scanner un QR code", "Récupère les morceaux d'un espace partagé, puis les nouveaux à chaque ouverture.", pal.primary, pal.on_primary) {
                    self.scanning = true;
                    cloud::scan_start();
                }
                if button(&mut ui, "Mode local", "Sans Internet : les morceaux sont ouverts depuis les fichiers de l'appareil.", pal.tonal, pal.text) {
                    js_set_local();
                    self.welcome = false;
                }
            });
    }

    fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some((id, title)) = self.confirm_delete.clone() else { return };
        let mut answer = None;
        egui::Window::new("Supprimer ce morceau ?")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(320.0);
                ui.heading("Supprimer ce morceau ?");
                ui.label(RichText::new(&title).strong());
                ui.label("Il sera retiré de la bibliothèque de cet appareil.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Annuler").clicked() {
                        answer = Some(false);
                    }
                    let del = egui::Button::new(RichText::new("Supprimer").color(Color32::WHITE))
                        .fill(Color32::from_rgb(190, 50, 42));
                    if ui.add(del).clicked() {
                        answer = Some(true);
                    }
                });
            });
        if let Some(yes) = answer {
            self.confirm_delete = None;
            if yes {
                library::remove_song(id, self.library_inbox.clone(), ctx.clone());
            }
        }
    }

    /// Rebuild the schedule after an option change WITHOUT losing the current
    /// playback position (tempo / instrument / part toggle).
    fn reschedule_keep_pos(&mut self) {
        let factor = self.tempo_factor;
        let was_playing = self.playing;
        let parts = self.parts;
        if let (Some(a), Some(song)) = (&mut self.audio, &self.song) {
            if a.is_scheduled() {
                let pos = a.position_ticks();
                a.schedule(song, factor, &parts, pos, false);
                if was_playing {
                    a.resume();
                } else {
                    a.suspend();
                }
            }
        }
    }
}

/// Finger-friendly sizes. Tablets are the main target, so the large sizes are
/// the default; phones get a tighter version to keep room for the chart.
fn apply_touch_style(ctx: &egui::Context, compact: bool) {
    use egui::{FontId, TextStyle};
    for (theme, mut v, pal) in [
        (egui::Theme::Dark, egui::Visuals::dark(), controls::DARK),
        (egui::Theme::Light, egui::Visuals::light(), controls::LIGHT),
    ] {
        v.panel_fill = pal.surface;
        v.window_fill = pal.surface;
        v.override_text_color = Some(pal.text);
        v.selection.bg_fill = pal.container;
        v.widgets.inactive.weak_bg_fill = pal.tonal;
        v.widgets.inactive.bg_fill = pal.tonal;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.rounding = 10.0.into();
        }
        ctx.set_visuals_of(theme, v);
    }
    ctx.all_styles_mut(|s| {
        let sp = &mut s.spacing;
        if compact {
            sp.button_padding = egui::vec2(9.0, 8.0);
            sp.interact_size.y = 36.0;
            sp.item_spacing = egui::vec2(8.0, 8.0);
            sp.icon_width = 22.0;
            sp.icon_width_inner = 14.0;
        } else {
            sp.button_padding = egui::vec2(14.0, 10.0);
            sp.interact_size = egui::vec2(48.0, 48.0);
            sp.item_spacing = egui::vec2(10.0, 8.0);
            sp.icon_width = 28.0;
            sp.icon_width_inner = 18.0;
            s.text_styles.insert(TextStyle::Body, FontId::proportional(17.0));
            s.text_styles.insert(TextStyle::Button, FontId::proportional(17.0));
            s.text_styles.insert(TextStyle::Small, FontId::proportional(13.0));
            s.text_styles.insert(TextStyle::Heading, FontId::proportional(24.0));
            s.text_styles.insert(TextStyle::Monospace, FontId::monospace(16.0));
        }
    });
}

/// One track of the mixer on its own line: on/off, instrument, volume. Narrow
/// screens put the volume on a second line, so it can never leave the screen.
/// Returns (track or instrument changed, volume changed).
fn track_row(
    ui: &mut egui::Ui,
    label: &str,
    on: &mut bool,
    instr: Option<&mut usize>,
    vol: &mut f32,
) -> (bool, bool) {
    const NAME_W: f32 = 120.0;
    const INSTR_W: f32 = 190.0;
    let mut changed = false;
    let mut vol_changed = false;
    let row_h = ui.spacing().interact_size.y;
    let narrow = ui.available_width() < 600.0;
    let cell = egui::Layout::left_to_right(egui::Align::Center);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(NAME_W, row_h), cell, |ui| {
            ui.set_min_width(NAME_W);
            changed |= ui.checkbox(on, label).changed();
        });
        ui.allocate_ui_with_layout(egui::vec2(INSTR_W, row_h), cell, |ui| {
            ui.set_min_width(INSTR_W);
            if let Some(instr) = instr {
                ui.add_enabled_ui(*on, |ui| {
                    egui::ComboBox::from_id_salt(label)
                        .width(INSTR_W - 10.0)
                        .selected_text(PRESETS[(*instr).min(PRESETS.len() - 1)].name)
                        .show_ui(ui, |ui| {
                            for (i, p) in PRESETS.iter().enumerate() {
                                changed |= ui.selectable_value(instr, i, p.name).changed();
                            }
                        });
                });
            }
        });
        if !narrow {
            vol_changed |= volume_slider(ui, vol, 420.0);
        }
    });
    if narrow {
        ui.horizontal(|ui| vol_changed |= volume_slider(ui, vol, 420.0));
    }
    (changed, vol_changed)
}

/// Map a 0-based absolute playback bar onto the chart bar, accounting for the
/// intro (played once), the chorus (repeated `choruses` times) and the ending.
fn chart_bar(abs_bar0: u16, s: &Song) -> u16 {
    let cb = s.chorus_begin.max(1);
    let ce = s.chorus_end.max(cb);
    let intro = cb - 1;
    let clen = (ce - cb + 1).max(1);
    let choruses = s.choruses.max(1);
    if abs_bar0 < intro {
        return abs_bar0 + 1;
    }
    let after = abs_bar0 - intro;
    let total_chorus = clen * choruses;
    if after < total_chorus {
        return cb + (after % clen);
    }
    (ce + 1 + (after - total_chorus)).min(s.form_bars.max(ce))
}

/// Total playback length in ticks — the linear performance (intro + chorus ×N +
/// ending), or the expanded melody if it runs longer. Mirrors the audio engine's
/// `end_tick`, so the progress bar reaches 100 % exactly when playback ends.
fn performance_ticks(s: &Song) -> u32 {
    let bar = TICKS_PER_BAR as u32;
    let cb = s.chorus_begin.max(1) as u32;
    let ce = s.chorus_end.max(s.chorus_begin).max(1) as u32;
    let form_bars = (s.form_bars as u32).max(ce);
    let clen = (ce + 1 - cb).max(1);
    let structural = (cb - 1) + clen * s.choruses.max(1) as u32 + (form_bars - ce);
    let melody_end = s.melody.iter().map(|n| n.tick + n.dur).max().unwrap_or(0);
    (structural * bar).max(melody_end).max(s.bars as u32 * bar).max(bar)
}

/// Index of the chord active at the given playback position (mapped to form).
fn active_chord(s: &Song, current_bar: u16, current_tick: u32) -> Option<usize> {
    if s.chords.is_empty() {
        return None;
    }
    let beat_tick = current_tick % TICKS_PER_BAR;
    let form_tick = (current_bar.saturating_sub(1) as u32) * TICKS_PER_BAR + beat_tick;
    s.chords
        .iter()
        .enumerate()
        .rev()
        .find(|(_, c)| c.tick <= form_tick)
        .map(|(i, _)| i)
        .or(Some(0))
}

/// (root pitch-class, is_minor) for a chord, for diagram rendering.
fn chord_root_minor(c: &parser::Chord) -> (u8, bool) {
    let name = parser::pitch_class_name(c.root);
    let suffix = c.text.get(name.len()..).unwrap_or("");
    (c.root, suffix.starts_with('m'))
}

/// A volume knob on a dB scale (−∞ … +12 dB, 0 dB = unity gain) — this
/// tracks the ear far better than a linear %. Stores the LINEAR gain in `*v`.
/// The master limiter catches the peaks, so the extra positive headroom is safe
/// for pushing a quiet track well above unity. Returns true if it changed.
///
/// Fills the rest of the line, up to `max_w` for the track itself.
fn volume_slider(ui: &mut egui::Ui, v: &mut f32, max_w: f32) -> bool {
    const FLOOR: f32 = -48.0; // slider bottom = mute (−∞)
    const CEIL: f32 = 12.0; // +12 dB ≈ ×4 linear
    let mut db = if *v <= 0.0001 { FLOOR } else { (20.0 * v.log10()).clamp(FLOOR, CEIL) };
    // Keep room for the value box next to the track.
    ui.spacing_mut().slider_width = (ui.available_size_before_wrap().x - 96.0).clamp(80.0, max_w);
    let resp = ui.add(
        egui::Slider::new(&mut db, FLOOR..=CEIL)
            .custom_formatter(|d, _| {
                if d <= FLOOR as f64 {
                    "−∞".to_owned()
                } else {
                    format!("{d:+.0} dB")
                }
            }),
    );
    if resp.changed() {
        *v = if db <= FLOOR { 0.0 } else { 10f32.powf(db / 20.0) };
        true
    } else {
        false
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let screen = ctx.screen_rect().size();
        let compact = screen.min_elem() < 600.0; // phones, in either orientation
        if self.compact != Some(compact) {
            self.compact = Some(compact);
            apply_touch_style(ctx, compact);
        }

        // Create the audio context up front so the page's touch handler can
        // resume() it (mobile browsers only unlock audio inside a real gesture).
        self.ensure_audio();

        // Diagnostics: rolling frame-time window + start the render-load monitor.
        let dt_ms = ctx.input(|i| i.unstable_dt) * 1000.0;
        if dt_ms.is_finite() && dt_ms > 0.0 {
            self.frames_ms.push(dt_ms);
            if self.frames_ms.len() > 240 {
                self.frames_ms.remove(0);
            }
        }
        if self.audio.is_some() && !self.audio_cap_started {
            js_start_audio_cap();
            self.audio_cap_started = true;
        }

        // Discreet build stamp (bottom-right) so you can tell which version a
        // device actually loaded — set by CI, "dev" for local builds. The live
        // FPS rides along in the same stamp: it costs nothing extra (this text
        // is drawn every frame anyway) and it updates while the app repaints —
        // i.e. during playback — so you can read the real FPS without opening
        // the Diag panel (which itself perturbs the measurement).
        {
            let build = option_env!("BUILD_INFO").unwrap_or("dev");
            let n = self.frames_ms.len();
            let stamp = if n > 0 {
                let avg = self.frames_ms.iter().sum::<f32>() / n as f32;
                let fps = if avg > 0.0 { 1000.0 / avg } else { 0.0 };
                format!("{build} · {fps:.0} fps")
            } else {
                build.to_string()
            };
            let r = ctx.screen_rect();
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("build_info"),
            ))
            .text(
                r.right_bottom() - egui::vec2(5.0, 3.0),
                egui::Align2::RIGHT_BOTTOM,
                &stamp,
                egui::FontId::monospace(10.0),
                Color32::from_gray(95),
            );
        }

        // Poll the native file input (read asynchronously after selection).
        if ctx.input(|i| i.time) < self.file_poll_until {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
            let picked = js_take_picked();
            if !picked.is_null() && !picked.is_undefined() {
                let name = js_sys::Reflect::get(&picked, &JsValue::from_str("name"))
                    .ok()
                    .and_then(|v| v.as_string())
                    .unwrap_or_default();
                if let Ok(b) = js_sys::Reflect::get(&picked, &JsValue::from_str("bytes")) {
                    *self.inbox.borrow_mut() = Some((name, js_sys::Uint8Array::new(&b).to_vec()));
                }
                self.file_poll_until = 0.0;
            }
        }

        // Drain any file picked asynchronously (file dialog OR library load).
        let pending = self.inbox.borrow_mut().take();
        if let Some((name, bytes)) = pending {
            self.load_bytes(name, bytes);
        }

        // Load the library list once on startup, then drain async updates.
        if !self.library_loaded {
            self.library_loaded = true;
            if library::available() {
                library::refresh(self.library_inbox.clone(), ctx.clone());
            }
        }
        if let Some(list) = self.library_inbox.borrow_mut().take() {
            self.library = list;
            // First load: if there are songs, open the library as the landing page.
            if !self.library_autoshown {
                self.library_autoshown = true;
                if !self.library.is_empty() {
                    self.show_library = true;
                }
            }
        }

        // Cloud space: load saved config once; if the page was opened with a
        // `#c=<config>` link/QR, ask before adopting it (known space: just pull).
        if !self.cloud_loaded {
            self.cloud_loaded = true;
            self.cloud = cloud::load_config();
            cloud::watch_hash(ctx.clone(), self.cfg_dirty.clone());
            self.cfg_dirty.set(true); // apply any `#c=` already in the URL
            if in_android_app() {
                if self.cloud.is_set() {
                    // Fetch the songs added to the space since last time.
                    cloud::sync_pull(self.cloud.clone(), self.cloud_inbox.clone(), self.library_inbox.clone(), ctx.clone());
                } else {
                    self.welcome = !js_is_local();
                }
            }
        }
        // Re-apply the config when the URL fragment changes (re-scan while open).
        if self.cfg_dirty.replace(false) {
            if let Some(c) = cloud::config_in_url() {
                cloud::clear_url_fragment();
                if c == self.cloud {
                    cloud::sync_pull(c, self.cloud_inbox.clone(), self.library_inbox.clone(), ctx.clone());
                } else {
                    self.pending_cfg = Some(c);
                }
            }
        }
        self.scan(ctx);
        self.confirm_space(ctx);
        if let Some(msg) = self.cloud_inbox.borrow_mut().take() {
            self.cloud_status = msg;
        }

        // Drag-and-drop import (one or many .MGU files at once).
        let dropped: Vec<(String, Vec<u8>)> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.bytes.as_ref().map(|b| (f.name.clone(), b.to_vec())))
                .collect()
        });
        if !dropped.is_empty() {
            self.import_files(dropped, ctx);
        }

        // Spacebar toggles play / pause — unless it is being typed in a field.
        if ctx.input(|i| i.key_pressed(egui::Key::Space))
            && !ctx.wants_keyboard_input()
            && self.song.is_some()
        {
            if self.playing {
                self.pause();
            } else {
                self.play();
            }
        }

        // Advance playback state.
        let mut current_tick = 0u32;
        let mut finished = false;
        if let Some(a) = &mut self.audio {
            if self.playing {
                a.pump(); // realise/prune the look-ahead window of notes
                finished = a.finished();
            }
            // Still scheduled while paused: the display stays where it stopped.
            if a.is_scheduled() {
                current_tick = a.position_ticks();
            }
        }
        if self.playing {
            ctx.request_repaint();
        }
        if finished {
            self.stop(); // reset so the next ▶ starts from the top
            current_tick = 0;
        }
        // Map the linear playback position onto the chart, which shows the form
        // once: intro plays, then the chorus repeats, then the ending.
        let abs_bar = (current_tick / TICKS_PER_BAR) as u16;
        let current_bar = match self.song.as_ref() {
            Some(s) if s.form_bars > 0 => chart_bar(abs_bar, s),
            _ => abs_bar + 1,
        };

        // The bar that will actually be played next (repeats included).
        let next_bar = self.song.as_ref().filter(|_| current_tick > 0 || self.playing).and_then(|s| {
            let next = abs_bar + 1;
            (s.form_bars > 0 && next as u32 * TICKS_PER_BAR < performance_ticks(s))
                .then(|| chart_bar(next, s))
        });

        // Tick requested via a chord-chart click (applied after the UI borrow).
        let mut seek_tick: Option<u32> = None;

        // Navigation: along the bottom when upright, down the left side otherwise
        // (height is what a landscape screen lacks).
        let portrait = screen.y > screen.x;
        use egui::Margin;
        if portrait {
            egui::TopBottomPanel::bottom("nav_bar")
                .frame(controls::bar_frame(ctx, Margin { left: 8.0, right: 8.0, top: 4.0, bottom: 16.0 }))
                .show_separator_line(false)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let size = egui::vec2(ui.available_width() / 5.0, 58.0);
                    ui.horizontal(|ui| self.destinations(ui, size, true));
                });
        } else {
            let (w, h) = if compact { (64.0, 50.0) } else { (92.0, 72.0) };
            egui::SidePanel::left("nav_rail")
                .frame(controls::bar_frame(ctx, Margin::symmetric(0.0, 8.0)))
                .show_separator_line(false)
                .resizable(false)
                .exact_width(w)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let size = egui::vec2(w, h);
                    if controls::destination(ui, size, Icon::Menu, "Morceaux", self.show_library, !compact) {
                        self.show_library = !self.show_library;
                    }
                    ui.add_space(if compact { 4.0 } else { 28.0 });
                    self.destinations(ui, size, !compact);
                });
        }
        egui::TopBottomPanel::top("header")
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                self.header(ui, current_tick, compact, portrait);
                ui.add_space(4.0);
            });
        egui::TopBottomPanel::bottom("transport")
            .frame(controls::bar_frame(ctx, Margin { left: 14.0, right: 14.0, top: 6.0, bottom: if portrait { 2.0 } else { 14.0 } }))
            .show_separator_line(false)
            .show(ctx, |ui| seek_tick = self.transport(ui, current_tick, compact));

        // Settings sheet, just above the transport bar: the count-in, the
        // instruments, the mix and the diagnostics.
        if self.show_settings {
            egui::TopBottomPanel::bottom("settings_sheet").show(ctx, |ui| {
                ui.add_space(6.0);
                let mut changed = false;
                let mut vol_changed = false;
                let mut reset = false;
                // Scrolls when it doesn't fit, so every knob stays reachable and
                // the chart keeps part of the screen.
                egui::ScrollArea::vertical()
                    .id_salt("settings")
                    .max_height(screen.y * 0.5)
                    // Without this the panel opens at its previous (folded) height.
                    .min_scrolled_height(screen.y * 0.5)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut self.count_in, "Décompte")
                                .on_hover_text("Un décompte batterie de 2 mesures avant le départ, comme dans Band-in-a-Box");
                            ui.separator();
                            reset = ui
                                .button("↺ Défaut")
                                .on_hover_text("Réinitialiser instruments, pistes et volumes")
                                .clicked();
                        });
                        let p = &mut self.parts;
                        for (c, v) in [
                            track_row(ui, "Mélodie", &mut p.melody_on, Some(&mut p.melody_instr), &mut self.vol_melody),
                            track_row(ui, "Accords", &mut p.chords_on, Some(&mut p.chords_instr), &mut self.vol_chords),
                            track_row(ui, "Cordes", &mut p.strings_on, Some(&mut p.strings_instr), &mut self.vol_strings),
                            track_row(ui, "Basse", &mut p.bass_on, Some(&mut p.bass_instr), &mut self.vol_bass),
                            track_row(ui, "Batterie", &mut p.drums_on, None, &mut self.vol_drums),
                        ] {
                            changed |= c;
                            vol_changed |= v;
                        }

                        // What was read from the file (it used to take a line
                        // above the chart all the time).
                        if let Some(song) = &self.song {
                            let mut info = format!(
                                "{}  —  {} notes de mélodie, {} accords",
                                self.file_name,
                                song.melody.len(),
                                song.chords.len()
                            );
                            if song.form_bars > 0 {
                                info.push_str(&format!("  ·  {} mes.", song.form_bars));
                                if song.choruses > 1 {
                                    info.push_str(&format!(
                                        " · boucle mes. {}–{} × {} chœurs",
                                        song.chorus_begin, song.chorus_end, song.choruses
                                    ));
                                }
                            }
                            ui.label(RichText::new(info).small().color(Color32::from_gray(130)));
                        }

                        // Diagnostics: render load, frame timing, exportable report.
                        // Throttled to ~4 rebuilds/s so the panel doesn't itself cost FPS.
                        let dr = egui::CollapsingHeader::new("📊 Diagnostics (perf audio)").show(ui, |ui| {
                            let now = ui.input(|i| i.time);
                            if now - self.diag_cache.0 > 0.25 {
                                self.diag_cache = (now, self.diag_report());
                            }
                            ui.label(RichText::new(&self.diag_cache.1).monospace().small());
                            if ui.button("📋 Copier le rapport").clicked() {
                                ui.ctx().copy_text(self.diag_cache.1.clone());
                            }
                        });
                        if dr.body_response.is_some() {
                            // Refresh the numbers a few times a second (not every frame).
                            ctx.request_repaint_after(std::time::Duration::from_millis(250));
                        }
                    });
                if reset {
                    self.reset_sound();
                } else {
                    if changed {
                        self.reschedule_keep_pos();
                    }
                    if vol_changed {
                        self.apply_volumes();
                    }
                }
                ui.add_space(4.0);
            });
        }

        // Right-hand collapsible panel: live chord diagram(s) for the current
        // (and next) chord. Data is gathered up front to avoid borrow clashes.
        type Diag = (String, u8, bool);
        let panel_chords: Option<(Diag, Option<Diag>)> = self.song.as_ref().and_then(|song| {
            active_chord(song, current_bar, current_tick).map(|i| {
                let c = &song.chords[i];
                let (r, m) = chord_root_minor(c);
                let cur = (c.text.clone(), r, m);
                let next = song.chords.get(i + 1).map(|n| {
                    let (r2, m2) = chord_root_minor(n);
                    (n.text.clone(), r2, m2)
                });
                (cur, next)
            })
        });
        // Upright screens: diagrams under the chart, side by side, so the chart keeps the
        // full width. Otherwise: a column on the right.
        let show_diagrams = self.show_chords && self.song.is_some();
        if show_diagrams && portrait && !self.show_settings {
            egui::TopBottomPanel::bottom("chord_panel_portrait").show_separator_line(false).show(ctx, |ui| {
                ui.add_space(4.0);
                // Height budget first, the width follows (a diagram is 150 × 214).
                let w = (screen.y * 0.27 * 150.0 / 214.0).min(ui.available_width() / 2.0 - 12.0);
                ui.columns(2, |cols| {
                    let Some((cur, next)) = &panel_chords else {
                        cols[0].label("Aucun accord.");
                        return;
                    };
                    let diagrams = [("EN COURS", Some(cur)), ("SUIVANT", next.as_ref())];
                    for ((title, diag), ui) in diagrams.into_iter().zip(cols.iter_mut()) {
                        let Some((name, root, minor)) = diag else { continue };
                        ui.vertical_centered(|ui| {
                            ui.set_max_width(w);
                            ui.label(RichText::new(title).small().color(Color32::from_gray(140)));
                            notation::chord_diagram(ui, name, *root, *minor, title == "EN COURS");
                        });
                    }
                });
                ui.add_space(4.0);
            });
        }
        egui::SidePanel::right("chord_panel")
            .resizable(true)
            .show_separator_line(false)
            .default_width(172.0)
            .width_range(150.0..=480.0)
            .show_animated(ctx, show_diagrams && !portrait, |ui| {
                ui.add_space(6.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    match &panel_chords {
                        Some(((cur_name, cur_r, cur_m), next)) => {
                            ui.label(RichText::new("EN COURS").small().color(Color32::from_gray(140)));
                            notation::chord_diagram(ui, cur_name, *cur_r, *cur_m, true);
                            if let Some((n_name, n_r, n_m)) = next {
                                ui.add_space(10.0);
                                ui.label(RichText::new("SUIVANT").small().color(Color32::from_gray(140)));
                                notation::chord_diagram(ui, n_name, *n_r, *n_m, false);
                            }
                        }
                        None => {
                            ui.label("Aucun accord.");
                        }
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    notation::finger_legend(ui);
                });
            });

        // Left collapsible panel: the local (IndexedDB) song library.
        let mut load_lib: Option<(f64, String)> = None;
        let mut del_lib: Option<(f64, String)> = None;
        let mut commit_rename: Option<(f64, String)> = None;
        let mut start_rename: Option<(f64, String)> = None;
        let (mut cl_save, mut cl_pull, mut cl_push, mut cl_newkey) = (false, false, false, false);
        let mut do_add = false;
        // Filtered + sorted snapshot, so the closure doesn't borrow self.library.
        let view: Vec<LibEntry> = {
            let q = self.library_search.to_lowercase();
            let title_of = |e: &LibEntry| if e.title.is_empty() { e.name.clone() } else { e.title.clone() };
            let mut v: Vec<LibEntry> = self
                .library
                .iter()
                .filter(|e| {
                    q.is_empty()
                        || title_of(e).to_lowercase().contains(&q)
                        || e.style.to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            if self.library_sort_tempo {
                v.sort_by_key(|e| e.tempo);
            } else {
                v.sort_by_key(|e| title_of(e).to_lowercase());
            }
            v
        };
        let mut lib_open = self.show_library;
        let pal = controls::palette(ctx);
        let margin = if compact { 12.0 } else { 24.0 };
        if lib_open {
            egui::Window::new("library")
            .title_bar(false)
            .resizable(false)
            .frame(egui::Frame::none().fill(pal.surface).inner_margin(margin))
            .fixed_size([screen.x - 2.0 * margin, screen.y - 2.0 * margin])
            .anchor(egui::Align2::LEFT_TOP, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_height(screen.y - 2.0 * margin);
                ui.horizontal(|ui| {
                    if controls::icon_button(ui, egui::vec2(48.0, 48.0), Icon::Back, Look::Plain)
                        .on_hover_text("Revenir au morceau")
                        .clicked()
                    {
                        lib_open = false;
                    }
                    ui.label(RichText::new("Morceaux").size(24.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::text_button(ui, 48.0, if compact { "Ouvrir" } else { "Ouvrir un fichier" }, true).clicked() {
                            // Native picker, one step (no Ok modal). Poll for the
                            // result for a while (the file is read asynchronously).
                            js_open_file();
                            self.file_poll_until = ctx.input(|i| i.time) + 120.0;
                        }
                    });
                });
                ui.add_space(6.0);

                // Search, and sort order.
                ui.horizontal(|ui| {
                    let sort_w = 96.0;
                    ui.add(
                        egui::TextEdit::singleline(&mut self.library_search)
                            .hint_text(RichText::new("Rechercher un titre ou un style").color(pal.muted.gamma_multiply(0.7)))
                            .font(egui::FontId::proportional(17.0))
                            .margin(egui::Margin::symmetric(16.0, 12.0))
                            .desired_width(ui.available_width() - sort_w - 20.0),
                    );
                    let label = if self.library_sort_tempo { "Tempo" } else { "A - Z" };
                    if controls::text_button(ui, 44.0, label, false).on_hover_text("Changer l'ordre de tri").clicked() {
                        self.library_sort_tempo = !self.library_sort_tempo;
                    }
                });

                // The song on screen is not in the library yet.
                let known = self.library.iter().any(|e| e.name == self.file_name);
                if self.user_song && !known {
                    if let Some(song) = &self.song {
                        let title = if song.title.is_empty() { &self.file_name } else { &song.title };
                        if controls::text_button(ui, 44.0, &format!("Ajouter « {title} » à la bibliothèque"), false).clicked() {
                            do_add = true;
                        }
                    }
                }
                if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                    ui.label(RichText::new("Déposez pour ajouter à la bibliothèque").strong().color(pal.primary));
                }
                ui.add_space(4.0);

                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    if view.is_empty() {
                        ui.add_space(12.0);
                        ui.label(RichText::new(if self.library.is_empty() {
                            "Aucun morceau enregistré. Ouvrez un fichier Band-in-a-Box ou MIDI, puis ajoutez-le ici."
                        } else {
                            "Aucun morceau ne correspond à la recherche."
                        }).color(pal.muted));
                        ui.add_space(12.0);
                    }
                    for e in &view {
                        let title = if e.title.is_empty() { &e.name } else { &e.title };
                        if let Some((_, buf)) = self.renaming.as_mut().filter(|(id, _)| *id == e.id) {
                            let mut close = false;
                            ui.horizontal(|ui| {
                                let r = ui.add(
                                    egui::TextEdit::singleline(buf)
                                        .font(egui::FontId::proportional(17.0))
                                        .margin(egui::Margin::symmetric(16.0, 12.0))
                                        .desired_width(ui.available_width() - 230.0),
                                );
                                if controls::text_button(ui, 44.0, "Renommer", true).clicked()
                                    || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                {
                                    commit_rename = Some((e.id, buf.clone()));
                                }
                                close = controls::text_button(ui, 44.0, "Annuler", false).clicked();
                            });
                            if close {
                                self.renaming = None;
                            }
                            continue;
                        }
                        let meta = format!(
                            "{} · {} BPM{}{}",
                            if e.key.is_empty() { "?" } else { &e.key },
                            e.tempo,
                            if e.style.is_empty() { "" } else { " · " },
                            e.style
                        );
                        let (row, open) = controls::song_row(ui, title, &meta, self.user_song && e.name == self.file_name, 56.0);
                        if open {
                            load_lib = Some((e.id, e.name.clone()));
                        }
                        // The rarer (and riskier) actions stay behind « ⋮ ».
                        let more = egui::Rect::from_min_max(egui::pos2(row.right() - 56.0, row.top()), row.max);
                        let mut more_ui = ui.new_child(egui::UiBuilder::new().max_rect(more).id_salt(e.id.to_bits()));
                        let button = controls::icon_button(&mut more_ui, more.size(), Icon::More, Look::Plain);
                        let popup = egui::Id::new("song_menu").with(e.id.to_bits());
                        if button.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(popup));
                        }
                        egui::popup::popup_below_widget(ui, popup, &button, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                            ui.set_min_width(190.0);
                            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                                if ui.button("Renommer").clicked() {
                                    start_rename = Some((e.id, title.clone()));
                                }
                                if ui.button("Télécharger").clicked() {
                                    let fname = if e.name.is_empty() { format!("{title}.MGU") } else { e.name.clone() };
                                    library::download(e.id, fname);
                                }
                                if ui.button("Supprimer").clicked() {
                                    del_lib = Some((e.id, title.clone()));
                                }
                            });
                        });
                    }
                    ui.add_space(12.0);

                    // ☁ Shared space (Supabase) — the QR/link carries the whole
                    // config. Full-width fields so it's usable on a phone.
                    egui::CollapsingHeader::new("☁ Espace partagé (synchro)").show(ui, |ui| {
                        let wide = f32::INFINITY;
                            if controls::text_button(ui, 44.0, "Scanner un QR code", true).clicked() {
                        self.scanning = true;
                        cloud::scan_start();
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("URL Supabase").small());
                        ui.add(egui::TextEdit::singleline(&mut self.cloud.url).desired_width(wide).hint_text("https://xxxx.supabase.co"));
                        ui.label(RichText::new("Clé publishable (sb_publishable_…)").small());
                        ui.add(egui::TextEdit::singleline(&mut self.cloud.anon).desired_width(wide));
                        if self.cloud.anon.starts_with("sb_secret_") {
                            ui.label(
                                RichText::new("⚠️ C'est la clé SECRÈTE ! Mets la clé publishable — la secrète donne un accès total et serait exposée dans le QR.")
                                    .color(Color32::from_rgb(225, 70, 55)).small(),
                            );
                        }
                        ui.label(RichText::new("Clé d'espace").small());
                        ui.horizontal(|ui| {
                            if ui.button("🎲").on_hover_text("Nouvel espace (clé aléatoire)").clicked() {
                                cl_newkey = true;
                            }
                            ui.add(egui::TextEdit::singleline(&mut self.cloud.space).desired_width(wide));
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("💾 Enregistrer").clicked() {
                                cl_save = true;
                            }
                            let on = self.cloud.is_set();
                            let secret = self.cloud.anon.starts_with("sb_secret_");
                            if ui.add_enabled(on, egui::Button::new("⬇ Récupérer")).clicked() {
                                cl_pull = true;
                            }
                            if ui.add_enabled(on, egui::Button::new("⬆ Envoyer")).clicked() {
                                cl_push = true;
                            }
                            if ui.add_enabled(on && !secret, egui::Button::new("🔗 Partager (QR)"))
                                .on_hover_text(if secret { "Désactivé : clé secrète" } else { "Lien + QR" })
                                .clicked()
                            {
                                self.show_qr = !self.show_qr;
                            }
                        });
                        if !self.cloud_status.is_empty() {
                            ui.label(RichText::new(&self.cloud_status).small().color(Color32::from_gray(150)));
                        }
                        if self.show_qr && self.cloud.is_set() {
                            let url = cloud::share_url(&self.cloud);
                            ui.add_space(4.0);
                            let qr = (ui.available_width() - 12.0).clamp(140.0, 420.0);
                            cloud::draw_qr(ui, &url, qr);
                            if ui.button("📋 Copier le lien").clicked() {
                                ui.ctx().copy_text(url);
                            }
                        }
                    });
                    if ui
                        .add_enabled(!self.library.is_empty(), egui::Button::new("Tout télécharger (zip)"))
                        .clicked()
                    {
                        library::download_all();
                    }
                    ui.label(
                        RichText::new(if in_android_app() {
                            "Les morceaux sont gardés dans l'application. La désinstaller les efface."
                        } else {
                            "Les morceaux sont gardés dans ce navigateur, même hors connexion. On peut aussi glisser des fichiers ici."
                        })
                            .small()
                            .color(pal.muted),
                    );
                    ui.add_space(24.0);
                });
            });
        }
        self.show_library = lib_open;
        if do_add {
            if let (Some(bytes), Some(song)) = (&self.current_bytes, &self.song) {
                let key = format!(
                    "{}{}",
                    parser::pitch_class_name(song.key_pc),
                    if song.key_minor { "m" } else { "" }
                );
                library::save_song(
                    self.file_name.clone(),
                    bytes.clone(),
                    song.title.clone(),
                    key,
                    song.tempo_bpm,
                    song.style.clone(),
                    self.library_inbox.clone(),
                    ctx.clone(),
                );
            }
        }
        if cl_newkey {
            self.cloud.space = cloud::random_key();
            cl_save = true;
        }
        if cl_save {
            cloud::save_config(&self.cloud);
        }
        if cl_pull {
            cloud::save_config(&self.cloud);
            cloud::sync_pull(self.cloud.clone(), self.cloud_inbox.clone(), self.library_inbox.clone(), ctx.clone());
        }
        if cl_push {
            cloud::save_config(&self.cloud);
            cloud::sync_push(self.cloud.clone(), self.cloud_inbox.clone(), ctx.clone());
        }
        if let Some(pair) = start_rename {
            self.renaming = Some(pair);
        }
        if let Some((id, title)) = commit_rename {
            library::rename_song(id, title, self.library_inbox.clone(), ctx.clone());
            self.renaming = None;
        }
        if let Some((id, name)) = load_lib {
            library::load(id, name, self.inbox.clone(), ctx.clone());
            self.show_library = false; // close the library once a song is picked
        }
        if del_lib.is_some() {
            self.confirm_delete = del_lib;
        }
        self.confirm_delete(ctx);
        self.welcome_screen(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(err) = &self.error {
                ui.colored_label(Color32::from_rgb(200, 60, 50), err);
                ui.separator();
            }
            let Some(song) = &self.song else {
                ui.label("Touchez « Morceaux » pour ouvrir un fichier Band-in-a-Box ou MIDI.");
                return;
            };

            let follow = self.playing; // auto-scroll only during playback
            let form_bar = |b: u16| if song.form_bars > 0 { chart_bar(b, song) } else { b + 1 };
            if self.view == View::Game {
                let (melody, has_chords) = (!song.melody.is_empty(), !song.chords.is_empty());
                if melody && has_chords {
                    ui.horizontal(|ui| {
                        for (chords, label) in [(false, "Mélodie"), (true, "Accords")] {
                            if controls::text_button(ui, 40.0, label, self.game_chords == chords).clicked() {
                                self.game_chords = chords;
                            }
                        }
                    });
                    ui.add_space(2.0);
                }
                let minor = |i: usize| chord_root_minor(&song.chords[i]).1;
                let chords = has_chords && (self.game_chords || !melody);
                game::highway(ui, song, &form_bar, &minor, current_tick, performance_ticks(song), chords);
                return;
            }
            let view_h = ui.available_height(); // before the ScrollArea hides it
            egui::ScrollArea::vertical().id_salt(self.view as u8).show(ui, |ui| match self.view {
                View::Chart => {
                    if let Some(tick) = notation::chord_chart(ui, song, current_bar, next_bar, view_h, follow) {
                        seek_tick = Some(tick);
                    }
                }
                View::Game => {} // drawn above
                View::Staff | View::Tab => {
                    let draw = if self.view == View::Staff { notation::staff } else { notation::tablature };
                    if let Some(tick) = draw(ui, song, &form_bar, current_tick, follow) {
                        seek_tick = Some(tick);
                    }
                }
            });
        });

        if let Some(tick) = seek_tick {
            // Debounce: absorb rapid repeated clicks on the same chord so we
            // don't pile up reschedules (which used to garble the audio).
            let now = ctx.input(|i| i.time);
            if now - self.last_seek_t > 0.10 {
                self.last_seek_t = now;
                self.seek_to_tick(tick);
            }
        }

        // Save once the finger is lifted, not at every step of a slider.
        if !ctx.input(|i| i.pointer.any_down()) {
            let settings = self.settings_string();
            if settings != self.saved_settings {
                js_save_settings(&settings);
                self.saved_settings = settings;
            }
        }

        let state = (self.playing, self.user_song);
        if self.page_state != Some(state) {
            self.page_state = Some(state);
            js_set_app_state(state.0, state.1);
        }
    }
}
