//! Oberflaeche
mod apps;
mod client;
mod dev;
mod inspector;
mod library;
mod links;
mod stage;
mod update;

use crate::audio::Snapshot;
use crate::config::{self, Action, Config, Key, Knob, Look, Page, PageRef, Target};
use crate::ipc::{Command, Live};
use crate::paint::{self, Painter};
use client::Client;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextureHandle, Ui, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

// ---------------------------------------------------------------- Aussehen
pub mod look {
    use eframe::egui::Color32;
    pub const BACK: Color32 = Color32::from_rgb(0x12, 0x14, 0x1A);
    pub const SIDE: Color32 = Color32::from_rgb(0x0D, 0x0F, 0x14);
    pub const CARD: Color32 = Color32::from_rgb(0x1B, 0x1E, 0x27);
    pub const RAISED: Color32 = Color32::from_rgb(0x27, 0x2B, 0x37);
    pub const LINE: Color32 = Color32::from_rgb(0x2C, 0x31, 0x3E);
    pub const TEXT: Color32 = Color32::from_rgb(0xE6, 0xE9, 0xF0);
    pub const SOFT: Color32 = Color32::from_rgb(0x9A, 0xA2, 0xB4);
    pub const ACCENT: Color32 = Color32::from_rgb(0x2F, 0xC4, 0xB2);
    pub const WARN: Color32 = Color32::from_rgb(0xF2, 0x6D, 0x5B);
}

pub mod sym {
    pub const MIXER: &str = "\u{e432}";
    pub const WAVE: &str = "\u{e802}";
    pub const LINKS: &str = "\u{eb5a}";
    pub const BOLT: &str = "\u{e2de}";
    pub const GEAR: &str = "\u{e272}";
    pub const MUTED: &str = "\u{e45a}";
    pub const SOUND: &str = "\u{e44a}";
    pub const LINK: &str = "\u{e2e2}";
    pub const PAGES: &str = "\u{e1ca}";
    pub const PHONES: &str = "\u{e2a6}";
    pub const USERS: &str = "\u{e68e}";
    pub const USER: &str = "\u{e4c2}";
    pub const PLUS: &str = "\u{e3d4}";
    pub const TRASH: &str = "\u{e4a6}";
    pub const UNDO: &str = "\u{e038}";
    pub const REDO: &str = "\u{e036}";
    pub const REFRESH: &str = "\u{e036}";
    pub const FOLDER: &str = "\u{e256}";
    pub const CLOSE: &str = "\u{e4f6}";
    pub const UP: &str = "\u{e13c}";
    pub const DOWN: &str = "\u{e136}";
    pub const GRIP: &str = "\u{eae2}";
    pub const PLAY: &str = "\u{e3d0}";
    pub const APP: &str = "\u{e5da}";
    pub const SEARCH: &str = "\u{e30c}";
    pub const ALERT: &str = "\u{e4e0}";
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

fn theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, data: &'static [u8]| fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
    add("inter", include_bytes!("../../assets/Inter-Regular.ttf"));
    add("inter-semi", include_bytes!("../../assets/Inter-SemiBold.ttf"));
    add("symbole", include_bytes!("../../assets/Symbole.ttf"));
    add("dejavu", include_bytes!("../../assets/DejaVuSans-Bold.ttf"));
    let list = |first: &str| vec![first.to_string(), "symbole".into(), "dejavu".into()];
    fonts.families.insert(FontFamily::Proportional, list("inter"));
    fonts.families.insert(FontFamily::Name("semi".into()), list("inter-semi"));
    fonts.families.insert(FontFamily::Name("dejavu".into()), vec!["dejavu".into()]);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        use egui::TextStyle as T;
        s.text_styles = [
            (T::Heading, semi(19.0)), (T::Body, FontId::proportional(14.0)), (T::Button, FontId::proportional(14.0)),
            (T::Small, FontId::proportional(12.0)), (T::Monospace, FontId::monospace(13.0)),
        ].into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.spacing.interact_size = vec2(34.0, 30.0);
        s.spacing.combo_width = 60.0;
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = look::BACK;
        v.window_fill = look::CARD;
        v.window_stroke = Stroke::new(1.0, look::LINE);
        v.extreme_bg_color = look::SIDE;
        v.selection.bg_fill = Color32::from_rgb(0x1D, 0x6E, 0x66);
        v.selection.stroke = Stroke::new(1.0, look::TEXT);
        v.hyperlink_color = look::ACCENT;
        v.override_text_color = Some(look::TEXT);
        v.weak_text_color = Some(look::SOFT);
        let r = CornerRadius::same(7);
        for (w, fill) in [(&mut v.widgets.inactive, look::RAISED), (&mut v.widgets.hovered, Color32::from_rgb(0x33, 0x39, 0x48)), (&mut v.widgets.active, Color32::from_rgb(0x3D, 0x44, 0x56)), (&mut v.widgets.open, look::RAISED)] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        // Kaestchen und Schienen heben sich staerker ab als Knoepfe
        v.widgets.inactive.bg_fill = Color32::from_rgb(0x40, 0x47, 0x5A);
        v.slider_trailing_fill = true;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, look::ACCENT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, look::LINE);
        v.widgets.noninteractive.corner_radius = r;
    });
}

pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(look::CARD).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semi(14.0)));
}

pub fn soft(text: impl Into<String>) -> RichText {
    RichText::new(text).color(look::SOFT).size(12.5)
}

// ---------------------------------------------------------------- Zustand
#[derive(Clone, Copy, PartialEq)]
enum View {
    Mixer,
    Sources,
    Actions,
    Links,
    Settings,
    Developer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Knob(usize),
    Key(usize),
    Extra(&'static str),
}

/// Was sich auf das Geraet ziehen laesst
#[derive(Clone, Debug)]
pub enum Load {
    Target { target: Target, label: String, icon: String },
    Action { action: Action, label: String, icon: String },
    Knob(usize),
    Key(usize),
}

/// Rueckmeldungen aus Dateidialogen und Hilfsprogrammen
pub enum Note {
    KnobIcon(usize, usize, PathBuf),
    KeyIcon(usize, usize, bool, PathBuf),
    Background(Option<usize>, PathBuf),
    Font(PathBuf),
    Message(String),
    Update(update::State),
    Installed,
    Log(String),
}

pub struct App {
    cfg: Config,
    path: PathBuf,
    broken: Option<String>,
    client: Client,
    live: Live,
    audio: Snapshot,
    links: crate::links::Info,
    access: crate::links::Access,
    view: View,
    page: usize,
    /// Seite, die das Geraet zuletzt gemeldet hat
    seen_page: usize,
    pick: Option<Pick>,
    undo: Vec<Config>,
    redo: Vec<Config>,
    before: Config,
    edited: Option<Instant>,
    group: Option<Instant>,
    stamp: Option<SystemTime>,
    backup: bool,
    painter: Painter,
    painter_for: (String, i64),
    icons: HashMap<(Look, u32), TextureHandle>,
    /// In diesem Bild noch erlaubte neue Symbole, damit lange Listen nicht ruckeln
    icon_budget: u32,
    backs: HashMap<String, TextureHandle>,
    programs: Vec<apps::Program>,
    watch: config::ProgramWatch,
    search: String,
    new_rule: String,
    notes: mpsc::Receiver<Note>,
    note: mpsc::Sender<Note>,
    message: Option<(String, Instant)>,
    /// Volumen, das gerade mit der Maus gezogen wird
    drag: Option<(Target, f32)>,
    started: bool,
    renewed: bool,
    update: update::State,
    searched: Option<Instant>,
    dev: dev::Dev,
}

pub fn run() -> Result<(), String> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png")).map_err(|e| e.to_string())?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Stream XL").with_app_id("stream-xl").with_inner_size([1240.0, 780.0]).with_min_inner_size([900.0, 600.0]).with_icon(icon),
        ..Default::default()
    };
    eframe::run_native("stream-xl", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx))))).map_err(|e| e.to_string())
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme(ctx);
        let path = config::path();
        let (cfg, broken) = match Config::load(&path) {
            Ok(c) => (c, None),
            Err(e) if path.exists() => (Config::parse(include_str!("../../assets/config.toml")).unwrap(), Some(e)),
            Err(_) => (Config::parse(include_str!("../../assets/config.toml")).unwrap(), None),
        };
        let (note, notes) = mpsc::channel();
        Self {
            painter: Painter::new(&cfg.display.font, cfg.display.font_size),
            painter_for: (cfg.display.font.clone(), cfg.display.font_size),
            stamp: modified(&path),
            before: cfg.clone(),
            cfg, path, broken, client: Client::start(ctx.clone()), live: Live::default(), audio: Snapshot::default(), links: Default::default(), access: crate::links::Access::load(), view: View::Mixer, page: 0, seen_page: 0,
            pick: None, undo: vec![], redo: vec![], edited: None, group: None, backup: false, icons: HashMap::new(), icon_budget: 0, backs: HashMap::new(),
            programs: apps::installed(), watch: config::ProgramWatch::new(), search: String::new(), new_rule: String::new(), notes, note, message: None, drag: None, started: false, renewed: false, update: Default::default(), searched: None, dev: Default::default(),
        }
    }

    pub fn page(&mut self) -> &mut Page {
        &mut self.cfg.pages[self.page]
    }

    fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }

    /// Seite hier und auf dem Geraet wechseln
    fn go(&mut self, page: usize) {
        self.page = page;
        self.pick = None;
        self.client.send(Command::Page(page));
    }

    fn icon(&mut self, ctx: &egui::Context, look: &Look, size: u32) -> Option<TextureHandle> {
        if look.icon.is_empty() {
            return None;
        }
        // Beschriftung und Schriftfarbe aendern das Symbol nicht
        let key = (Look { label: String::new(), text_color: look.color, ..look.clone() }, size);
        if self.icons.len() > 1500 {
            self.icons.clear();
        }
        if !self.icons.contains_key(&key) {
            if self.icon_budget == 0 {
                ctx.request_repaint();
                return None;
            }
            self.icon_budget -= 1;
            let img = self.painter.icon(look, size);
            let img = egui::ColorImage::from_rgba_unmultiplied([size as usize; 2], img.as_raw());
            self.icons.insert(key.clone(), ctx.load_texture("symbol", img, egui::TextureOptions::LINEAR));
        }
        self.icons.get(&key).cloned()
    }

    fn back(&mut self, ctx: &egui::Context) -> TextureHandle {
        let value = self.cfg.background(self.page).to_string();
        if self.backs.len() > 40 {
            self.backs.clear();
        }
        self.backs.entry(value).or_insert_with_key(|v| {
            let img = paint::background(v);
            let img = egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
            ctx.load_texture("hintergrund", img, egui::TextureOptions::LINEAR)
        }).clone()
    }

    // ------------------------------------------------------------ Speichern
    /// Aenderungen erkennen, fuer Rueckgaengig merken und kurz danach speichern
    fn track(&mut self, ctx: &egui::Context) {
        if self.cfg != self.before {
            if self.group.is_none_or(|g| g.elapsed() > Duration::from_millis(900)) {
                self.undo.push(self.before.clone());
                if self.undo.len() > 100 {
                    self.undo.remove(0);
                }
            }
            self.redo.clear();
            self.touched();
            self.group = Some(Instant::now());
        }
        if let Some(at) = self.edited {
            let wait = Duration::from_millis(250);
            if at.elapsed() >= wait {
                self.edited = None;
                self.save();
            } else {
                ctx.request_repaint_after(wait - at.elapsed());
            }
        }
    }

    fn touched(&mut self) {
        self.before = self.cfg.clone();
        self.edited = Some(Instant::now());
    }

    fn save(&mut self) {
        if self.broken.is_some() {
            return;
        }
        if !self.backup {
            self.backup = true;
            let _ = std::fs::copy(&self.path, self.path.with_extension("toml.bak"));
        }
        match self.cfg.save(&self.path) {
            Ok(()) => {
                self.stamp = modified(&self.path);
                self.client.send(Command::Reload);
            }
            Err(e) => self.say(format!("Noch nicht gespeichert: {e}")),
        }
    }

    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(c) = from.pop() {
            to.push(std::mem::replace(&mut self.cfg, c));
            self.page = self.page.min(self.cfg.pages.len() - 1);
            self.group = None;
            self.touched();
        }
    }

    /// Wurde die Datei ausserhalb geaendert, gilt die neue Fassung
    fn check_file(&mut self) {
        let now = modified(&self.path);
        if self.edited.is_none() && now.is_some() && now != self.stamp {
            self.stamp = now;
            match Config::load(&self.path) {
                Ok(c) => {
                    self.broken = None;
                    if c != self.cfg {
                        self.cfg = c.clone();
                        self.before = c;
                        self.page = self.page.min(self.cfg.pages.len() - 1);
                        self.say("Die Datei wurde außerhalb geändert und neu geladen");
                    }
                }
                Err(e) => self.broken = Some(e),
            }
        }
    }

    fn receive(&mut self) {
        while let Ok(n) = self.notes.try_recv() {
            let text = |p: PathBuf| p.to_string_lossy().into_owned();
            match n {
                Note::KnobIcon(p, i, f) => if let Some(page) = self.cfg.pages.get_mut(p) { page.knobs[i].icon = text(f) },
                Note::KeyIcon(p, i, on, f) => if let Some(page) = self.cfg.pages.get_mut(p) {
                    if on { page.keys[i].on_icon = Some(text(f)) } else { page.keys[i].icon = text(f) }
                },
                Note::Background(None, f) => self.cfg.display.background = text(f),
                Note::Background(Some(p), f) => if let Some(page) = self.cfg.pages.get_mut(p) { page.background = Some(text(f)) },
                Note::Font(f) => self.cfg.display.font = text(f),
                Note::Message(m) => self.say(m),
                Note::Update(s) => self.update = s,
                Note::Installed => self.restart(),
                Note::Log(t) => self.dev.set_log(t),
            }
        }
    }

    /// Dateidialog in einem eigenen Faden, damit die Oberflaeche weiterlaeuft
    pub fn ask_file(&self, ctx: &egui::Context, title: &str, kinds: &'static [&'static str], done: impl FnOnce(PathBuf) -> Note + Send + 'static) {
        let (note, ctx, title) = (self.note.clone(), ctx.clone(), title.to_string());
        std::thread::spawn(move || {
            if let Some(f) = rfd::FileDialog::new().set_title(title).add_filter("Dateien", kinds).pick_file() {
                let _ = note.send(done(f));
                ctx.request_repaint();
            }
        });
    }

    fn command_line(&self, ctx: &egui::Context, program: &str, args: &[&str], ok: &str) {
        let (note, ctx, ok) = (self.note.clone(), ctx.clone(), ok.to_string());
        let mut c = std::process::Command::new(program);
        c.args(args);
        std::thread::spawn(move || {
            let text = match c.output() {
                Ok(o) if o.status.success() => ok,
                Ok(o) => {
                    let all = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).trim().to_string();
                    format!("Hat nicht geklappt: {}", all.lines().last().unwrap_or("ohne Meldung"))
                }
                Err(e) => format!("Hat nicht geklappt: {e}"),
            };
            let _ = note.send(Note::Message(text));
            ctx.request_repaint();
        });
    }

    /// Dienst und Tonkanaele einrichten, im Hintergrund
    fn setup(&mut self, ctx: &egui::Context) {
        let script = crate::scripts().join("setup.sh");
        if script.is_file() {
            self.say("Richte Dienst und Tonkanäle ein, das dauert einen Moment …");
            self.command_line(ctx, "bash", &[&script.to_string_lossy()], "Alles eingerichtet");
        } else {
            self.say("Die Einrichtung gibt es nur in der installierten Fassung");
        }
    }

    /// Beim ersten Start einrichten, nach einem Update den Dienst erneuern
    fn first_steps(&mut self, ctx: &egui::Context) {
        if !self.started {
            self.started = true;
            let mark = self.path.with_file_name("eingerichtet");
            if !mark.exists() && crate::scripts().join("setup.sh").is_file() {
                self.setup(ctx);
            }
        }
        if !self.renewed && self.client.online() && !self.live.version.is_empty() && self.live.version != env!("CARGO_PKG_VERSION") {
            self.renewed = true;
            self.command_line(ctx, "systemctl", &["--user", "restart", "stream-xl.service"], "Dienst nach dem Update neu gestartet");
        }
    }

    // ------------------------------------------------------------ Seiten
    fn fix_pages(&mut self, change: impl Fn(&mut PageRef) -> bool) {
        let keep = |a: &mut config::Actions| a.0.retain_mut(|a| if let Action::Page(p) = a { change(p) } else { true });
        for p in &mut self.cfg.pages {
            for k in &mut p.knobs {
                k.press.iter_mut().for_each(keep);
                [&mut k.hold, &mut k.left, &mut k.right].into_iter().for_each(keep);
            }
            p.keys.iter_mut().flat_map(|k| [&mut k.press, &mut k.hold]).for_each(keep);
        }
        self.cfg.buttons.values_mut().for_each(keep);
    }

    fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| n == "next" || n == "previous" || self.cfg.pages.iter().any(|p| p.name == n);
        if !taken(base) { base.into() } else { (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap() }
    }

    fn add_page(&mut self, copy: Option<usize>) {
        let mut page = copy.map(|i| self.cfg.pages[i].clone()).unwrap_or_else(|| Page { knobs: vec![Knob::default(); 4], keys: vec![Key::default(); 4], ..Default::default() });
        page.name = self.free_name(if copy.is_some() { &page.name } else { "Neue Seite" });
        self.cfg.pages.push(page);
        self.save_now();
        self.go(self.cfg.pages.len() - 1);
    }

    fn delete_page(&mut self, gone: usize) {
        if self.cfg.pages.len() < 2 {
            return;
        }
        let name = self.cfg.pages.remove(gone).name;
        self.fix_pages(|p| match p {
            PageRef::Name(n) => *n != name,
            PageRef::Nr(i) if *i == gone as i64 + 1 => false,
            PageRef::Nr(i) => { if *i > gone as i64 + 1 { *i -= 1 } true }
        });
        self.save_now();
        self.go(gone.min(self.cfg.pages.len() - 1));
    }

    fn swap_pages(&mut self, a: usize, b: usize) {
        self.cfg.pages.swap(a, b);
        let (x, y) = (a as i64 + 1, b as i64 + 1);
        self.fix_pages(|p| { if let PageRef::Nr(i) = p { if *i == x { *i = y } else if *i == y { *i = x } } true });
        self.save_now();
        self.go(b);
    }

    fn rename_page(&mut self, i: usize, name: String) {
        let old = std::mem::replace(&mut self.cfg.pages[i].name, name.clone());
        self.fix_pages(|p| { if *p == PageRef::Name(old.clone()) { *p = PageRef::Name(name.clone()) } true });
    }

    /// Vor einem Seitenwechsel muss der Dienst die neue Datei kennen
    fn save_now(&mut self) {
        self.undo.push(self.before.clone());
        self.redo.clear();
        self.group = None;
        self.before = self.cfg.clone();
        self.edited = None;
        self.save();
    }

    // ------------------------------------------------------------ Rahmen
    fn sidebar(&mut self, ui: &mut Ui) {
        ui.add_space(18.0);
        ui.label(RichText::new("Stream XL").font(semi(22.0)));
        ui.add_space(20.0);
        for (view, icon, text) in [(View::Mixer, sym::MIXER, "Mixer"), (View::Sources, sym::WAVE, "Audioquellen"), (View::Actions, sym::BOLT, "Aktionen"), (View::Links, sym::LINKS, "Verbindungen"), (View::Settings, sym::GEAR, "Einstellungen"), (View::Developer, sym::APP, "Entwickler")] {
            if view == View::Developer && !self.cfg.developer {
                continue;
            }
            let on = self.view == view;
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), egui::Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
            let fill = if on { look::RAISED } else if r.hovered() { look::CARD } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(rect, 8, fill);
            let color = if on { look::TEXT } else { look::SOFT };
            ui.painter().text(rect.left_center() + vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, icon, FontId::proportional(18.0), if on { look::ACCENT } else { color });
            ui.painter().text(rect.left_center() + vec2(42.0, 0.0), egui::Align2::LEFT_CENTER, text, if on { semi(14.0) } else { FontId::proportional(14.0) }, color);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.view = view;
                self.pick = None;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(14.0);
            let (color, text) = match (self.client.online(), self.live.connected) {
                (false, _) => (look::WARN, "Dienst läuft nicht"),
                (_, false) => (Color32::from_rgb(0xE8, 0xB3, 0x3A), "Gerät nicht verbunden"),
                _ => (look::ACCENT, "Verbunden"),
            };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, color);
                ui.label(soft(text));
            });
            self.update_button(ui);
            if !self.client.online() && ui.button("Dienst starten").clicked() {
                self.command_line(ui.ctx(), "systemctl", &["--user", "start", "stream-xl.service"], "Dienst gestartet");
            }
        });
    }

    fn topbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let mut act: Option<Box<dyn FnOnce(&mut Self)>> = None;
            for i in 0..self.cfg.pages.len() {
                let on = i == self.page;
                let name = self.cfg.pages[i].name.clone();
                let text = RichText::new(&name).font(semi(13.5)).color(if on { look::TEXT } else { look::SOFT });
                let b = egui::Button::new(text).fill(if on { look::RAISED } else { Color32::TRANSPARENT }).stroke(if on { Stroke::new(1.0, look::ACCENT) } else { Stroke::new(1.0, look::LINE) });
                let r = ui.add(b);
                if r.clicked() {
                    act = Some(Box::new(move |s| s.go(i)));
                }
                // Bleibt beim Klick ins Namensfeld offen
                egui::Popup::context_menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    let mut text = name.clone();
                    ui.label(soft("Name der Seite"));
                    if ui.add(egui::TextEdit::singleline(&mut text).margin(Margin::symmetric(8, 6))).changed() && !text.trim().is_empty() && !["next", "previous"].contains(&text.as_str()) && !self.cfg.pages.iter().any(|p| p.name == text) {
                        self.rename_page(i, text);
                    }
                    ui.separator();
                    if ui.button("Kopie anlegen").clicked() { act = Some(Box::new(move |s| s.add_page(Some(i)))); ui.close(); }
                    if i > 0 && ui.button("Nach links").clicked() { act = Some(Box::new(move |s| s.swap_pages(i, i - 1))); ui.close(); }
                    if i + 1 < self.cfg.pages.len() && ui.button("Nach rechts").clicked() { act = Some(Box::new(move |s| s.swap_pages(i, i + 1))); ui.close(); }
                    if self.cfg.pages.len() > 1 && ui.button(RichText::new("Seite löschen").color(look::WARN)).clicked() { act = Some(Box::new(move |s| s.delete_page(i))); ui.close(); }
                });
            }
            if ui.button(sym::PLUS).on_hover_text("Neue Seite").clicked() {
                act = Some(Box::new(|s| s.add_page(None)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(sym::REDO)).on_hover_text("Wiederholen").clicked() { act = Some(Box::new(|s| s.step(false))); }
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new(sym::UNDO)).on_hover_text("Rückgängig").clicked() { act = Some(Box::new(|s| s.step(true))); }
            });
            if let Some(f) = act {
                f(self);
            }
        });
    }

    fn banner(&mut self, ui: &mut Ui) {
        let text = self.broken.clone().map(|e| (format!("In der Konfiguration steckt ein Fehler, deshalb wird nichts gespeichert:\n{e}"), true))
            .or_else(|| self.live.config_error.clone().map(|e| (format!("Der Dienst lehnt die Konfiguration ab: {e}"), false)))
            .or_else(|| self.message.as_ref().filter(|m| m.1.elapsed() < Duration::from_secs(6)).map(|m| (m.0.clone(), false)));
        let Some((text, broken)) = text else { return };
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        egui::Frame::new().fill(look::CARD).stroke(Stroke::new(1.0, look::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(sym::ALERT).color(look::ACCENT));
                ui.label(text);
                if broken && ui.button("Mit der Standardbelegung neu beginnen").on_hover_text("Die fehlerhafte Datei bleibt als config.toml.defekt liegen").clicked() {
                    match std::fs::rename(&self.path, self.path.with_extension("toml.defekt")) {
                        Ok(()) => { self.broken = None; self.save(); }
                        Err(e) => self.say(e.to_string()),
                    }
                }
            });
        });
    }
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        (self.live, self.audio, self.links) = self.client.state();
        links::learn(&self.links);
        self.first_steps(&ctx);
        self.update_tick(&ctx);
        if self.view == View::Developer {
            if self.cfg.developer { self.dev_tick(&ctx) } else { self.view = View::Settings }
        }
        self.icon_budget = 16;
        if self.watch.changed() {
            self.programs = apps::installed();
            self.icons.clear();
        }
        ctx.request_repaint_after(config::ProgramWatch::EVERY);
        self.receive();
        self.check_file();
        // Seitenwechsel am Geraet uebernehmen
        if self.live.connected && self.live.page != self.seen_page {
            self.seen_page = self.live.page;
            if self.live.page != self.page && self.live.page < self.cfg.pages.len() {
                self.page = self.live.page;
                self.pick = None;
            }
        }
        let key = (self.cfg.display.font.clone(), self.cfg.display.font_size);
        if key != self.painter_for {
            self.painter = Painter::new(&key.0, key.1);
            self.painter_for = key;
            self.icons.clear();
        }
        if !ctx.egui_wants_keyboard_input() {
            use egui::{Key as K, Modifiers as M};
            if ctx.input_mut(|i| i.consume_key(M::COMMAND | M::SHIFT, K::Z) || i.consume_key(M::COMMAND, K::Y)) { self.step(false); }
            else if ctx.input_mut(|i| i.consume_key(M::COMMAND, K::Z)) { self.step(true); }
            if ctx.input(|i| i.key_pressed(K::Escape)) { self.pick = None; }
        }

        let frame = |fill| egui::Frame::new().fill(fill).inner_margin(Margin::symmetric(14, 0));
        egui::Panel::left("leiste").exact_size(210.0).resizable(false).show_separator_line(false).frame(frame(look::SIDE)).show(ui, |ui| self.sidebar(ui));
        if matches!(self.view, View::Sources | View::Actions) {
            egui::Panel::left("auswahl").exact_size(330.0).resizable(false).frame(frame(look::BACK)).show(ui, |ui| {
                ui.add_space(16.0);
                if self.view == View::Sources { self.sources(ui) } else { self.actions(ui) }
            });
        }
        if self.pick.is_some() && self.view == View::Mixer {
            egui::Panel::right("felder").exact_size(340.0).resizable(false).frame(frame(look::BACK)).show(ui, |ui| {
                ui.add_space(16.0);
                self.inspector(ui);
            });
        }
        egui::CentralPanel::default().frame(frame(look::BACK)).show(ui, |ui| {
            ui.add_space(16.0);
            self.banner(ui);
            if self.view == View::Settings {
                self.settings(ui);
            } else if self.view == View::Links {
                self.connections(ui);
            } else if self.view == View::Developer {
                self.developer(ui);
            } else {
                self.topbar(ui);
                self.stage(ui);
            }
        });
        self.track(&ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.edited.is_some() {
            self.save();
        }
    }
}
