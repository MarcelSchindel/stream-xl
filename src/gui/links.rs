//! Seite "Verbindungen" und alles, was sich daraus auf das Geraet legen laesst
use super::{App, Load, card, heading, look, soft, sym};
use crate::config::{Action, Target};
use crate::ipc::Command;
use crate::links::{Access, Info, NAMES, Phase};
use eframe::egui::{self, RichText, TextEdit, Ui, vec2};
use std::cell::RefCell;
use std::collections::HashMap;

pub fn title(name: &str) -> &'static str {
    match name {
        "discord" => "Discord",
        "obs" => "OBS",
        "home" => "Home Assistant",
        _ => "Twitch",
    }
}

thread_local! {
    /// Namen der Geraete aus Home Assistant
    static FRIENDLY: RefCell<HashMap<String, String>> = RefCell::default();
}

pub fn learn(info: &Info) {
    FRIENDLY.with_borrow_mut(|f| *f = info.entities.iter().cloned().collect());
}

/// Lesbarer Name einer Verbindung
pub fn name(link: &str) -> String {
    let (group, rest) = link.split_once(':').unwrap_or(("", link));
    let fixed = match link {
        "discord:mic" => "Mikrofon",
        "discord:output" => "Kopfhörer",
        "discord:leave" => "Auflegen",
        "obs:record" => "Aufnahme",
        "obs:pause" => "Aufnahme pausieren",
        "obs:stream" => "Stream",
        "obs:virtualcam" => "Virtuelle Kamera",
        "obs:replay" => "Wiedergabepuffer",
        "obs:save" => "Wiedergabe sichern",
        "twitch:clip" => "Clip erstellen",
        "twitch:marker" => "Marker setzen",
        "twitch:live" => "Live",
        _ => "",
    };
    if !fixed.is_empty() {
        return format!("{}: {fixed}", title(group));
    }
    let more = |start: &str, text: &str| rest.strip_prefix(start).map(|r| format!("{}: {text}{}", title(group), r.replace('|', " / ")));
    match group {
        "home" => FRIENDLY.with_borrow(|f| f.get(rest).cloned()).unwrap_or_else(|| rest.into()),
        _ => more("scene:", "Szene ").or(more("input:", "")).or(more("show:", "")).or(more("join:", "Kanal ")).or(more("chat:", "Chat ")).unwrap_or_else(|| link.into()),
    }
}

/// Ohne den Namen des Programms, fuer die kurze Beschriftung auf dem Geraet
pub fn short(link: &str) -> String {
    let full = name(link);
    let text = if link.starts_with("home:") { full.as_str() } else { full.split_once(": ").map_or(full.as_str(), |t| t.1) };
    let text = text.strip_prefix("Szene ").unwrap_or(text);
    text.rsplit(" / ").next().unwrap_or(text).to_string()
}

fn icon(link: &str) -> &'static str {
    match link.split_once(':').unwrap_or(("", "")) {
        ("discord", "mic") => "MIC",
        ("discord", "output") => "KH",
        ("discord", _) => "TEL",
        ("obs", "record") => "REC",
        ("obs", "pause") => "II",
        ("obs", "stream") => "ON",
        ("obs", "virtualcam") => "CAM",
        ("obs", "replay" | "save") => "↺",
        ("obs", r) if r.starts_with("scene:") => "SZ",
        ("obs", r) if r.starts_with("show:") => "◉",
        ("obs", _) => "♪",
        ("home", r) => match r.split('.').next().unwrap_or("") {
            "light" => "☀",
            "scene" => "★",
            "cover" => "≡",
            "media_player" => "♪",
            "script" | "automation" => "▶",
            "button" | "input_button" => "◉",
            _ => "I/O",
        },
        ("twitch", "clip") => "CLP",
        ("twitch", "marker") => "◆",
        ("twitch", _) => "…",
        _ => "?",
    }
}

/// Hat diese Verbindung einen Zustand, den eine Taste zeigen kann?
pub fn has_state(link: &str) -> bool {
    !(link.starts_with("twitch:") && link != "twitch:live" || link == "obs:save" || link.starts_with("discord:join:") || ["home:scene.", "home:button.", "home:input_button."].iter().any(|p| link.starts_with(p)))
}

/// Laesst sich die Verbindung mit einem Regler stufenlos stellen?
pub fn has_level(link: &str) -> bool {
    matches!(link, "discord:mic" | "discord:output") || ["obs:input:", "home:light.", "home:media_player.", "home:fan.", "home:cover.", "home:humidifier."].iter().any(|p| link.starts_with(p))
}

/// Alles Ausloesbare, nach Programm geordnet
pub fn triggers(info: &Info) -> Vec<(&'static str, Vec<String>)> {
    let mut out = Vec::new();
    for n in NAMES.into_iter().filter(|n| info.on(n)) {
        let fixed: &[&str] = match n {
            "discord" => &["discord:mic", "discord:output", "discord:leave"],
            "obs" => &["obs:record", "obs:pause", "obs:stream", "obs:virtualcam", "obs:replay", "obs:save"],
            "twitch" => &["twitch:clip", "twitch:marker", "twitch:chat:Hallo"],
            _ => &[],
        };
        let mut list: Vec<String> = fixed.iter().map(|s| s.to_string()).collect();
        if n == "obs" {
            list.extend(info.scenes.iter().map(|s| format!("obs:scene:{s}")));
            list.extend(info.inputs.iter().map(|s| format!("obs:input:{s}")));
            list.extend(info.sources.iter().map(|(s, q)| format!("obs:show:{s}|{q}")));
        } else if n == "home" {
            const KINDS: [(&str, &[&str]); 9] = [
                ("Licht", &["light"]), ("Szenen", &["scene"]), ("Schalter", &["switch", "input_boolean"]), ("Medienplayer", &["media_player"]), ("Rollläden", &["cover"]),
                ("Lüfter und Klima", &["fan", "humidifier"]), ("Knöpfe", &["button", "input_button"]), ("Skripte", &["script"]), ("Automationen", &["automation"]),
            ];
            for (group, kinds) in KINDS {
                let list: Vec<String> = info.entities.iter().filter(|e| e.0.split('.').next().is_some_and(|k| kinds.contains(&k))).map(|e| format!("home:{}", e.0)).collect();
                if !list.is_empty() {
                    out.push((group, list));
                }
            }
            continue;
        }
        out.push((title(n), list));
    }
    out
}

pub fn action_load(link: &str) -> Load {
    Load::Action { action: Action::Link(link.into()), label: short(link), icon: icon(link).into() }
}

pub fn target_load(link: &str) -> Load {
    Load::Target { target: Target::Link(link.into()), label: short(link), icon: icon(link).into() }
}

pub fn sign(link: &str) -> &'static str {
    icon(link)
}

/// Auswahl einer Verbindung, mit Suche
pub fn choose(ui: &mut Ui, id: &str, link: &mut String, info: &Info, wanted: impl Fn(&str) -> bool) {
    let search = ui.scope_id().with((id, "suche"));
    let button = egui::Button::new(RichText::new(name(link))).truncate().min_size(vec2(ui.available_width(), 30.0));
    let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::from_button(button).config(config).ui(ui, |ui| {
        ui.set_width(280.0);
        let mut text: String = ui.data(|d| d.get_temp(search)).unwrap_or_default();
        ui.add(TextEdit::singleline(&mut text).hint_text("Suchen").margin(egui::Margin::symmetric(8, 6)).desired_width(f32::INFINITY));
        let find = text.trim().to_lowercase();
        ui.data_mut(|d| d.insert_temp(search, text));
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            let mut any = false;
            for (group, list) in triggers(info) {
                let list: Vec<_> = list.into_iter().filter(|l| wanted(l) && name(l).to_lowercase().contains(&find)).collect();
                if list.is_empty() {
                    continue;
                }
                any = true;
                ui.label(soft(group));
                for l in list {
                    if ui.selectable_label(*link == l, name(&l)).clicked() {
                        *link = l;
                        ui.close();
                    }
                }
            }
            if !any {
                ui.label(soft("Nichts gefunden. Verbindungen richtest du links unter „Verbindungen“ ein."));
            }
        });
    });
}

fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str, secret: bool) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(120.0, 30.0), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(13.0), look::SOFT);
        let r = ui.add(TextEdit::singleline(text).password(secret).hint_text(hint).desired_width(ui.available_width() - 10.0));
        let mut paste = false;
        r.context_menu(|ui| paste = ui.button("Einfügen").clicked());
        if paste {
            // Ersetzt den bisherigen Inhalt
            text.clear();
            r.request_focus();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
    });
}

impl App {
    pub(super) fn connections(&mut self, ui: &mut Ui) {
        ui.heading("Verbindungen");
        ui.label(soft("Zugangsdaten bleiben auf diesem Rechner und sind nur für deinen Benutzer lesbar."));
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(640.0);
            for n in NAMES {
                card(ui, |ui| {
                    let status = self.links.status.get(n).cloned().unwrap_or_default();
                    ui.horizontal(|ui| {
                        heading(ui, title(n));
                        let color = match status.phase {
                            Phase::Off => look::LINE,
                            Phase::Ready => look::ACCENT,
                            Phase::Login => look::WARN,
                            Phase::Waiting => egui::Color32::from_rgb(0xE8, 0xB3, 0x3A),
                        };
                        let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, color);
                        ui.add(egui::Label::new(soft(if status.text.is_empty() { "Nicht eingerichtet" } else { &status.text })).wrap());
                    });
                    ui.push_id(n, |ui| self.connection(ui, n));
                    if let Some((url, code)) = &status.code {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Code:");
                            ui.label(RichText::new(code).font(super::semi(18.0)).color(look::ACCENT));
                            if ui.button("Im Browser öffnen").clicked() {
                                self.command_line(ui.ctx(), "xdg-open", &[url], "Browser geöffnet");
                            }
                        });
                    }
                });
            }
            ui.add_space(12.0);
        });
    }

    fn connection(&mut self, ui: &mut Ui, n: &'static str) {
        let mut open = None;
        let a = &mut self.access;
        match n {
            "discord" => {
                ui.collapsing("So geht es", |ui| {
                    ui.label("1. Im Discord-Entwicklerportal auf „New Application“ klicken und einen Namen vergeben.");
                    ui.label(format!("2. Unter „OAuth2“ bei „Redirects“ {} eintragen und speichern.", "http://localhost"));
                    ui.label("3. Dort Client-ID und Client-Secret kopieren und hier einfügen.");
                    ui.label("4. „Anmelden“ drücken und die Anfrage in Discord bestätigen.");
                    if ui.link("Entwicklerportal öffnen").clicked() { open = Some("https://discord.com/developers/applications"); }
                    ui.label(soft("Funktioniert mit der normalen Discord-App, nicht mit Discord im Browser oder Vesktop."));
                });
                field(ui, "Client-ID", &mut a.discord.client_id, "", false);
                field(ui, "Client-Secret", &mut a.discord.client_secret, "", true);
            }
            "obs" => {
                ui.collapsing("So geht es", |ui| {
                    ui.label("In OBS unter „Werkzeuge“ > „WebSocket-Servereinstellungen“ den Server einschalten. Dort steht auch das Passwort.");
                });
                field(ui, "Adresse", &mut a.obs.address, "localhost:4455", false);
                field(ui, "Passwort", &mut a.obs.password, "", true);
            }
            "home" => {
                ui.collapsing("So geht es", |ui| {
                    ui.label("In Home Assistant links unten auf dein Profil klicken, dann „Sicherheit“. Ganz unten einen „Langlebigen Zugangstoken“ erstellen und hier einfügen.");
                    ui.label(soft("Damit gehen Hue, Shelly und alles andere, was dort eingerichtet ist. Schlösser und Alarmanlagen sind ausgenommen."));
                });
                field(ui, "Adresse", &mut a.home.url, "http://homeassistant.local:8123", false);
                field(ui, "Zugangstoken", &mut a.home.token, "", true);
            }
            _ => {
                ui.collapsing("So geht es", |ui| {
                    ui.label("1. In der Twitch-Entwicklerkonsole eine Anwendung registrieren.");
                    ui.label("2. Weiterleitungs-URL: http://localhost, Clienttyp: Öffentlich.");
                    ui.label("3. Die Client-ID hier einfügen, „Anmelden“ drücken und den Code im Browser bestätigen.");
                    if ui.link("Entwicklerkonsole öffnen").clicked() { open = Some("https://dev.twitch.tv/console/apps"); }
                });
                field(ui, "Client-ID", &mut a.twitch.client_id, "", false);
            }
        }
        if let Some(url) = open {
            self.command_line(ui.ctx(), "xdg-open", &[url], "Im Browser geöffnet");
        }
        let login = matches!(n, "discord" | "twitch");
        ui.horizontal(|ui| {
            let mut filled = self.access.clone();
            if n == "obs" && filled.obs.address.trim().is_empty() {
                filled.obs.address = "localhost:4455".into();
            }
            let online = self.client.online();
            let b = ui.add_enabled(online && filled.ready(n), egui::Button::new(if login { "Anmelden" } else { "Verbinden" }));
            if b.on_disabled_hover_text(if online { "Erst die Felder ausfüllen" } else { "Der Dienst läuft nicht" }).clicked() {
                self.access = filled;
                self.save_access();
                if login {
                    self.client.send(Command::Login(n.into()));
                }
            }
            if Access::load().ready(n) && ui.button("Trennen").on_hover_text("Löscht die Zugangsdaten auf diesem Rechner").clicked() {
                match n {
                    "discord" => self.access.discord = Default::default(),
                    "obs" => self.access.obs = Default::default(),
                    "home" => self.access.home = Default::default(),
                    _ => self.access.twitch = Default::default(),
                }
                self.save_access();
            }
        });
    }

    fn save_access(&mut self) {
        match self.access.save() {
            Ok(()) => self.client.send(Command::Access),
            Err(e) => self.say(format!("Zugangsdaten nicht gespeichert: {e}")),
        }
    }
}

/// Aufklappbare Gruppe. Lange Listen sind anfangs zu, bei einer Suche ist alles offen.
pub fn fold(ui: &mut Ui, group: &str, count: usize, searching: bool, add: impl FnOnce(&mut Ui)) {
    card(ui, |ui| {
        let text = RichText::new(format!("{group}  ({count})")).font(super::semi(14.0));
        egui::CollapsingHeader::new(text).id_salt((group, searching)).default_open(searching || count <= 12).show_unindented(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            add(ui);
        });
    });
}

pub fn hint(ui: &mut Ui) {
    ui.label(soft(format!("{} Discord, OBS, Licht und mehr richtest du unter „Verbindungen“ ein.", sym::LINKS)));
}
