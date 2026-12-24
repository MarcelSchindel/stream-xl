//! Rechte Spalte: das ausgewaehlte Feld einrichten
use super::stage::target_name;
use super::{App, Note, Pick, card, heading, look, semi, soft, sym};
use crate::audio::Snapshot;
use crate::links::Info;
use crate::config::{Action, Actions, Color, Key, Knob, Light, Look, PageRef, Target, Volume};
use crate::ipc::Command;
use crate::proto::FULL;
use eframe::egui::{self, Color32, ComboBox, DragValue, RichText, Slider, TextEdit, Ui};

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "svg", "bmp", "gif"];
const SWATCHES: [&str; 8] = ["#40a0f8", "#50d060", "#f0b030", "#f85030", "#e060a0", "#b070f8", "#30b0a0", "#909090"];

pub fn extra_name(name: &str) -> &'static str {
    match name {
        "mute" => "Stumm-Taste",
        "page" => "Seiten-Taste",
        "link" => "Ketten-Taste",
        "mix" => "Creator / Audience",
        _ => "Kopfhörer-Regler",
    }
}

pub fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(80.0, 30.0), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(13.0), look::SOFT);
        add(ui);
    });
}

fn color_row(ui: &mut Ui, label: &str, c: &mut Color) {
    row(ui, label, |ui| {
        ui.color_edit_button_srgb(&mut c.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        for s in SWATCHES {
            let v: Color = s.parse().unwrap();
            let (r, b) = ui.allocate_exact_size(egui::vec2(15.0, 17.0), egui::Sense::click());
            ui.painter().circle_filled(r.center(), if b.hovered() { 7.5 } else { 6.5 }, super::stage::color(v));
            if *c == v {
                ui.painter().circle_stroke(r.center(), 7.5, egui::Stroke::new(1.5, Color32::WHITE));
            }
            if b.clicked() {
                *c = v;
            }
        }
    });
}

pub fn pick_target(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, t: &mut Target, audio: &Snapshot, info: &Info) {
    let width = ui.available_width();
    ui.vertical(|ui| {
        ComboBox::from_id_salt(&id).width(width).selected_text(target_name(t)).height(420.0).show_ui(ui, |ui| {
            ui.selectable_value(t, Target::None, "Nichts");
            ui.label(soft("Ausgänge des Geräts"));
            for i in 3..8 {
                ui.selectable_value(t, Target::Hw(i), target_name(&Target::Hw(i)));
            }
            ui.label(soft("Eingänge des Geräts"));
            for i in 0..3 {
                ui.selectable_value(t, Target::Hw(i), target_name(&Target::Hw(i)));
            }
            ui.label(soft("System"));
            ui.selectable_value(t, Target::Sink("default".into()), "Standardausgang");
            ui.selectable_value(t, Target::Source("default".into()), "Standardmikrofon");
            ui.label(soft("Programme"));
            let mut seen = std::collections::BTreeSet::new();
            for a in audio.apps.iter().filter_map(|a| a.names.first()).filter(|n| seen.insert(n.to_string())) {
                ui.selectable_value(t, Target::App(a.clone()), a);
            }
            if ui.selectable_label(false, "Anderes Programm …").clicked() {
                *t = Target::App("Name".into());
            }
            let first = super::links::triggers(info).into_iter().flat_map(|g| g.1).find(|l| super::links::has_level(l));
            if let Some(l) = first {
                ui.label(soft("Verbindungen"));
                if ui.selectable_label(matches!(t, Target::Link(_)), "Discord, OBS, Licht …").clicked() && !matches!(t, Target::Link(_)) {
                    *t = Target::Link(l);
                }
            }
        });
        if let Target::Link(l) = t {
            super::links::choose(ui, "ziel", l, info, |l| super::links::has_level(l) || super::links::has_state(l));
        }
        if let Target::App(name) = t {
            let mut text = name.clone();
            let r = ui.add(TextEdit::singleline(&mut text).desired_width(width - 10.0).hint_text("Name des Programms"));
            r.on_hover_text("Ein Teil des Namens genügt, zum Beispiel discord");
            if text != *name && !text.trim().is_empty() {
                *name = text;
            }
        }
    });
}

fn kinds() -> [(&'static str, Action); 12] {
    [
        ("Programm oder Befehl starten", Action::Run("firefox".into())),
        ("Webseite oder Datei öffnen", Action::Open("https://".into())),
        ("Medien steuern", Action::Media("play-pause".into())),
        ("Stumm umschalten", Action::ToggleMute(Target::Source("default".into()))),
        ("Stumm schalten", Action::Mute(Target::Source("default".into()))),
        ("Ton einschalten", Action::Unmute(Target::Source("default".into()))),
        ("Lautstärke ändern", Action::Volume(Volume { target: Target::Sink("default".into()), step: Some(5.0), set: None })),
        ("Seite wechseln", Action::Page(PageRef::Name("next".into()))),
        ("Helligkeit", Action::Brightness(40)),
        ("Alles stumm schalten", Action::MuteAll),
        ("Verbindung auslösen", Action::Link("obs:record".into())),
        ("Kurz warten", Action::Wait(0.5)),
    ]
}

fn kind_name(a: &Action) -> &'static str {
    kinds().into_iter().find(|(_, k)| std::mem::discriminant(k) == std::mem::discriminant(a)).map_or("", |k| k.0)
}

pub fn media_name(m: &str) -> &str {
    match m {
        "play-pause" => "Wiedergabe / Pause",
        "play" => "Wiedergabe",
        "pause" => "Pause",
        "stop" => "Stopp",
        "next" => "Nächster Titel",
        "previous" => "Vorheriger Titel",
        other => other,
    }
}

/// Liste von Aktionen bearbeiten
fn edit_actions(ui: &mut Ui, id: &str, list: &mut Actions, pages: &[String], audio: &Snapshot, info: &Info) {
    let mut change: Option<(usize, i8)> = None;
    let count = list.0.len();
    for (i, a) in list.0.iter_mut().enumerate() {
        ui.push_id((id, i), |ui| {
            egui::Frame::new().fill(look::BACK).corner_radius(8).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(kind_name(a)).font(semi(13.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(6.0, 4.0);
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if ui.button(sym::CLOSE).on_hover_text("Entfernen").clicked() { change = Some((i, 0)); }
                        if i + 1 < count && ui.button(sym::DOWN).clicked() { change = Some((i, 1)); }
                        if i > 0 && ui.button(sym::UP).clicked() { change = Some((i, -1)); }
                    });
                });
                let w = ui.available_width();
                match a {
                    Action::Run(t) | Action::Open(t) => {
                        let mut text = t.clone();
                        ui.add(TextEdit::singleline(&mut text).desired_width(w - 10.0));
                        if text != *t && !text.trim().is_empty() {
                            *t = text;
                        }
                    }
                    Action::Media(m) => {
                        ComboBox::from_id_salt("medien").width(w).selected_text(media_name(m)).show_ui(ui, |ui| {
                            for k in crate::config::MEDIA {
                                ui.selectable_value(m, k.to_string(), media_name(k));
                            }
                        });
                    }
                    Action::Mute(t) | Action::Unmute(t) | Action::ToggleMute(t) => pick_target(ui, "ziel", t, audio, info),
                    Action::Volume(v) => {
                        pick_target(ui, "ziel", &mut v.target, audio, info);
                        ui.horizontal(|ui| {
                            let mut fixed = v.set.is_some();
                            ui.selectable_value(&mut fixed, false, "Schritt");
                            ui.selectable_value(&mut fixed, true, "Fest auf");
                            if fixed != v.set.is_some() {
                                (v.set, v.step) = if fixed { (Some(50.0), None) } else { (None, Some(5.0)) };
                            }
                            if let Some(s) = &mut v.set { ui.add(DragValue::new(s).range(0.0..=100.0).suffix(" %")); }
                            if let Some(s) = &mut v.step { ui.add(DragValue::new(s).range(-100.0..=100.0).suffix(" %")).on_hover_text("Negativ macht leiser"); }
                        });
                    }
                    Action::Page(p) => {
                        let name = |p: &PageRef| match p {
                            PageRef::Name(n) if n == "next" => "Nächste Seite".to_string(),
                            PageRef::Name(n) if n == "previous" => "Vorherige Seite".to_string(),
                            PageRef::Name(n) => n.clone(),
                            PageRef::Nr(i) => pages.get((*i - 1).max(0) as usize).cloned().unwrap_or_default(),
                        };
                        ComboBox::from_id_salt("seite").width(w).selected_text(name(p)).show_ui(ui, |ui| {
                            for n in ["next", "previous"].into_iter().chain(pages.iter().map(String::as_str)) {
                                let v = PageRef::Name(n.into());
                                let text = name(&v);
                                ui.selectable_value(p, v, text);
                            }
                        });
                    }
                    Action::Brightness(b) => {
                        let mut back = *b < 0;
                        let mut v = b.abs().max(1);
                        ui.add(Slider::new(&mut v, 1..=100).suffix(" %"));
                        ui.checkbox(&mut back, "Beim nächsten Mal wieder normal");
                        *b = if back { -v } else { v };
                    }
                    Action::Wait(s) => { ui.add(Slider::new(s, 0.0..=10.0).suffix(" s")); }
                    Action::Link(l) => {
                        super::links::choose(ui, "verbindung", l, info, |_| true);
                        // Freier Text fuer Chat und Marker
                        for start in ["twitch:chat:", "twitch:marker:"] {
                            if let Some(t) = l.strip_prefix(start) {
                                let mut text = t.to_string();
                                ui.add(TextEdit::singleline(&mut text).desired_width(w - 10.0).hint_text("Text"));
                                if !text.is_empty() { *l = format!("{start}{text}"); }
                                break;
                            }
                        }
                    }
                    Action::MuteAll => {}
                }
            });
        });
    }
    match change {
        Some((i, 0)) => drop(list.0.remove(i)),
        Some((i, d)) => list.0.swap(i, (i as isize + d as isize) as usize),
        None => {}
    }
    ui.menu_button(format!("{}  Aktion hinzufügen", sym::PLUS), |ui| {
        for (name, a) in kinds() {
            if ui.button(name).clicked() {
                list.0.push(a);
                ui.close();
            }
        }
    });
}

impl App {
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        let Some(pick) = self.pick.clone() else { return };
        let title = match &pick {
            Pick::Knob(i) => format!("Regler {}", i + 1),
            Pick::Key(i) => format!("Taste {}", i + 1),
            Pick::Extra(n) => extra_name(n).to_string(),
        };
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(sym::CLOSE).on_hover_text("Schließen").clicked() { self.pick = None; }
                match pick {
                    Pick::Knob(i) if ui.button(sym::TRASH).on_hover_text("Regler leeren").clicked() => self.page().knobs[i] = Knob::default(),
                    Pick::Key(i) if ui.button(sym::TRASH).on_hover_text("Taste leeren").clicked() => self.page().keys[i] = Key::default(),
                    _ => {}
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink(false).id_salt((self.page, title_id(&pick))).show(ui, |ui| {
            match pick {
                Pick::Knob(i) => self.knob(ui, i),
                Pick::Key(i) => self.key(ui, i),
                Pick::Extra(n) => self.special(ui, n),
            }
            ui.add_space(16.0);
        });
    }

    fn icon_row(&mut self, ui: &mut Ui, icon: &mut String, color: Color, note: impl FnOnce(std::path::PathBuf) -> Note + Send + 'static) {
        row(ui, "Symbol", |ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
            let look = Look { label: String::new(), icon: icon.clone(), color, text_color: color, dim: false };
            if let Some(t) = self.icon(ui.ctx(), &look, 64) {
                egui::Image::new((t.id(), r.size())).paint_at(ui, r);
            }
            let name = icon.strip_prefix("app:").or(icon.contains('/').then(|| icon.rsplit('/').next().unwrap_or(""))).map(str::to_string);
            if let Some(name) = name {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(sym::CLOSE).on_hover_text("Symbol entfernen").clicked() { icon.clear(); }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(name).truncate()));
                });
            } else {
                ui.add(TextEdit::singleline(icon).desired_width(ui.available_width() - 10.0).hint_text("1 bis 3 Zeichen"));
            }
        });
        row(ui, "", |ui| {
            let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            egui::containers::menu::MenuButton::new(format!("{} Programm", sym::APP)).config(config).ui(ui, |ui| {
                if let Some(new) = self.program_icons(ui) {
                    *icon = new;
                    ui.close();
                }
            });
            if ui.button(format!("{} Bild", sym::FOLDER)).clicked() {
                self.ask_file(ui.ctx(), "Symbol wählen", PICTURES, note);
            }
        });
    }

    /// Symbole aller installierten Programme zum Anklicken
    fn program_icons(&mut self, ui: &mut Ui) -> Option<String> {
        const SIZE: f32 = 44.0;
        ui.set_width(6.0 * SIZE + 14.0);
        let search = ui.add(TextEdit::singleline(&mut self.search).hint_text("Suchen").margin(egui::Margin::symmetric(8, 6)).desired_width(f32::INFINITY));
        if ui.memory(|m| m.focused().is_none()) {
            search.request_focus();
        }
        let find = self.search.trim().to_lowercase();
        let mut seen = std::collections::BTreeSet::new();
        let list: Vec<(String, String)> = self.programs.iter().filter(|p| !p.icon.is_empty() && p.name.to_lowercase().contains(&find) && seen.insert(p.icon.clone())).map(|p| (p.name.clone(), p.icon_text())).collect();
        if list.is_empty() {
            ui.label(soft("Kein installiertes Programm gefunden."));
        }
        let mut chosen = None;
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        egui::ScrollArea::vertical().max_height(6.0 * SIZE).show_rows(ui, SIZE, list.len().div_ceil(6), |ui, rows| {
            for line in list.chunks(6).skip(rows.start).take(rows.len()) {
                ui.horizontal(|ui| {
                    for (name, icon) in line {
                        let (r, b) = ui.allocate_exact_size(egui::vec2(SIZE, SIZE), egui::Sense::click());
                        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                        if b.hovered() {
                            ui.painter().rect_filled(r.shrink(2.0), 7.0, look::RAISED);
                        }
                        let look = Look { label: String::new(), icon: icon.clone(), color: Color([0x50, 0x60, 0x80]), text_color: Color([255; 3]), dim: false };
                        if let Some(t) = self.icon(ui.ctx(), &look, 64) {
                            let at = egui::Rect::from_center_size(r.center(), egui::vec2(30.0, 30.0));
                            egui::Image::new((t.id(), at.size())).paint_at(ui, at);
                        }
                        if b.on_hover_text(name).clicked() {
                            chosen = Some(icon.clone());
                        }
                    }
                });
            }
        });
        if chosen.is_some() {
            self.search.clear();
        }
        chosen
    }

    fn knob(&mut self, ui: &mut Ui, i: usize) {
        let page = self.page;
        let mut k = self.cfg.pages[page].knobs[i].clone();
        let pages: Vec<String> = self.cfg.pages.iter().map(|p| p.name.clone()).collect();
        let audio = self.audio.clone();
        let info = self.links.clone();
        card(ui, |ui| {
            heading(ui, "Regelt");
            let before = k.target.clone();
            pick_target(ui, "regelt", &mut k.target, &audio, &info);
            // Leeres Feld gleich passend beschriften
            if let (Target::App(name), true) = (&k.target, k.target != before && k.label.is_empty() && k.icon.is_empty()) {
                let names = audio.apps.iter().find(|a| a.matches(name)).map_or(vec![name.clone()], |a| a.names.clone());
                if let Some(p) = super::apps::find(&self.programs, &names) {
                    (k.label, k.icon) = (p.name.clone(), p.icon_text());
                }
            }
            if let (Some((v, muted)), false) = (self.live.knobs[i], k.target.is_none()) {
                ui.horizontal(|ui| {
                    let mut p = v as f32 / FULL as f32 * 100.0;
                    if ui.button(RichText::new(if muted { sym::MUTED } else { sym::SOUND }).color(if muted { look::WARN } else { look::TEXT })).on_hover_text("Stumm schalten").clicked() {
                        self.client.send(Command::Mute(k.target.clone(), !muted));
                    }
                    if self.mixes(&k.target).is_some() {
                        ui.label(soft("Schaltet beide Mixe stumm"));
                        return;
                    }
                    ui.spacing_mut().slider_width = ui.available_width() - 62.0;
                    if ui.add(Slider::new(&mut p, 0.0..=100.0).fixed_decimals(0).suffix(" %")).changed() {
                        self.client.send(Command::Volume(k.target.clone(), (p * 100.0) as i32));
                    }
                });
                if let (Some(both), Target::Hw(c)) = (self.mixes(&k.target), &k.target) {
                    for (mix, name) in [(0, "Creator"), (1, "Audience")] {
                        row(ui, name, |ui| {
                            let mut p = both[mix] as f32 / FULL as f32 * 100.0;
                            ui.spacing_mut().slider_width = ui.available_width() - 66.0;
                            if ui.add(Slider::new(&mut p, 0.0..=100.0).fixed_decimals(0).suffix(" %")).changed() {
                                self.client.send(Command::MixVolume(*c, mix, (p * 100.0) as i32));
                            }
                        });
                    }
                    ui.label(soft("Creator ist für dich, Audience für deinen Stream."));
                }
            } else if matches!(k.target, Target::App(_)) {
                ui.label(soft("Das Programm gibt gerade keinen Ton aus."));
            }
        });
        card(ui, |ui| {
            heading(ui, "Aussehen");
            row(ui, "Text", |ui| { ui.add(TextEdit::singleline(&mut k.label).desired_width(ui.available_width() - 10.0)); });
            self.icon_row(ui, &mut k.icon, k.color, move |f| Note::KnobIcon(page, i, f));
            color_row(ui, "Farbe", &mut k.color);
            color_row(ui, "Wenn stumm", &mut k.muted_color);
            color_row(ui, "Schrift", &mut k.text_color);
        });
        card(ui, |ui| {
            heading(ui, "Drücken");
            let mut own = k.press.is_some() || k.target.is_none();
            if !k.target.is_none() {
                ui.checkbox(&mut own, "Eigene Aktion statt Stummschalten");
            }
            if own {
                let mut list = k.press.clone().unwrap_or_default();
                edit_actions(ui, "druecken", &mut list, &pages, &audio, &info);
                k.press = if list.0.is_empty() && k.target.is_none() { None } else { Some(list) };
            } else {
                k.press = None;
            }
        });
        card(ui, |ui| {
            heading(ui, "Lange drücken");
            edit_actions(ui, "halten", &mut k.hold, &pages, &audio, &info);
        });
        card(ui, |ui| {
            heading(ui, "Drehen");
            let mut own = k.turns();
            let before = own;
            ui.checkbox(&mut own, "Eigene Aktionen statt Lautstärke");
            if own && !before {
                k.left = Actions(vec![Action::Media("previous".into())]);
                k.right = Actions(vec![Action::Media("next".into())]);
            } else if !own {
                (k.left, k.right) = Default::default();
            }
            if own {
                ui.label(soft("Nach links"));
                edit_actions(ui, "links", &mut k.left, &pages, &audio, &info);
                ui.label(soft("Nach rechts"));
                edit_actions(ui, "rechts", &mut k.right, &pages, &audio, &info);
            } else if !matches!(k.target, Target::Hw(_) | Target::None) {
                row(ui, "Schrittweite", |ui| { ui.add(DragValue::new(&mut k.step).range(0.05..=20.0).speed(0.05).suffix(" %")); });
            }
        });
        self.cfg.pages[page].knobs[i] = k;
    }

    fn key(&mut self, ui: &mut Ui, i: usize) {
        let page = self.page;
        let mut k = self.cfg.pages[page].keys[i].clone();
        let pages: Vec<String> = self.cfg.pages.iter().map(|p| p.name.clone()).collect();
        let audio = self.audio.clone();
        let info = self.links.clone();
        card(ui, |ui| {
            heading(ui, "Drücken");
            edit_actions(ui, "druecken", &mut k.press, &pages, &audio, &info);
            if !k.press.0.is_empty() && ui.button(format!("{}  Ausprobieren", sym::PLAY)).clicked() {
                self.client.send(Command::Do(k.press.clone()));
            }
        });
        card(ui, |ui| {
            heading(ui, "Aussehen");
            row(ui, "Text", |ui| { ui.add(TextEdit::singleline(&mut k.label).desired_width(ui.available_width() - 10.0)); });
            self.icon_row(ui, &mut k.icon, k.color, move |f| Note::KeyIcon(page, i, false, f));
            color_row(ui, "Farbe", &mut k.color);
            color_row(ui, "Schrift", &mut k.text_color);
            row(ui, "Licht", |ui| {
                let text = |l| match l { Light::Auto => "Wenn belegt", Light::On => "Immer an", Light::Off => "Aus", Light::State => "Wenn stumm oder aktiv" };
                ComboBox::from_id_salt("licht").width(ui.available_width()).selected_text(text(k.light)).show_ui(ui, |ui| {
                    for l in [Light::Auto, Light::On, Light::Off, Light::State] {
                        ui.selectable_value(&mut k.light, l, text(l));
                    }
                });
            });
        });
        card(ui, |ui| {
            heading(ui, "Anders aussehen, wenn stumm oder aktiv:");
            pick_target(ui, "zustand", &mut k.state, &audio, &info);
            if !k.state.is_none() {
                let mut label = k.on_label.clone().unwrap_or_else(|| k.label.clone());
                row(ui, "Text", |ui| { ui.add(TextEdit::singleline(&mut label).desired_width(ui.available_width() - 10.0)); });
                k.on_label = (label != k.label).then_some(label);
                let mut icon = k.on_icon.clone().unwrap_or_else(|| k.icon.clone());
                self.icon_row(ui, &mut icon, k.on_color.unwrap_or(k.color), move |f| Note::KeyIcon(page, i, true, f));
                k.on_icon = (icon != k.icon).then_some(icon);
                let mut c = k.on_color.unwrap_or(k.color);
                color_row(ui, "Farbe", &mut c);
                k.on_color = (c != k.color).then_some(c);
            }
        });
        card(ui, |ui| {
            heading(ui, "Lange drücken");
            edit_actions(ui, "halten", &mut k.hold, &pages, &audio, &info);
        });
        self.cfg.pages[page].keys[i] = k;
    }

    fn special(&mut self, ui: &mut Ui, name: &'static str) {
        if name == "mix" {
            card(ui, |ui| {
                heading(ui, "Am Gerät aktiv");
                ui.horizontal(|ui| {
                    for (mix, text) in [(0, "Creator"), (1, "Audience")] {
                        if ui.add_enabled(self.live.connected, egui::Button::selectable(self.live.mix == mix, text)).clicked() {
                            self.client.send(Command::Mix(mix));
                        }
                    }
                });
                ui.label(soft("Die Regler ändern den aktiven Mix, und er läuft auf der Kopfhörer-Buchse. Am Line Out kommt unabhängig davon immer derselbe Mix heraus."));
            });
        }
        if matches!(name, "mix" | "link") {
            ui.label(soft("Diese Taste schaltet das Gerät immer auch selbst. Hier legst du fest, was zusätzlich passiert."));
        }
        let pages: Vec<String> = self.cfg.pages.iter().map(|p| p.name.clone()).collect();
        let audio = self.audio.clone();
        let info = self.links.clone();
        for (key, title) in [(name.to_string(), "Drücken"), (format!("{name}_hold"), "Lange drücken")] {
            card(ui, |ui| {
                heading(ui, title);
                let old = self.cfg.button(&key);
                let mut list = old.clone();
                edit_actions(ui, &key, &mut list, &pages, &audio, &info);
                if list != old {
                    self.cfg.buttons.insert(key.clone(), list);
                }
            });
        }
    }
}

fn title_id(p: &Pick) -> String {
    format!("{p:?}")
}
