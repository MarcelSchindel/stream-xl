//! Listen links: Tonquellen und Aktionen zum Ziehen, dazu die Einstellungen
use super::inspector::media_name;
use super::stage::target_name;
use super::{App, Load, Note, card, heading, look, soft, sym};
use crate::config::{Action, Color, Look, Meter, PageRef, Target};
use crate::ipc::Command;
use crate::proto::{FULL, HARDWARE};
use eframe::egui::{self, ComboBox, CursorIcon, RichText, Sense, Slider, TextEdit, Ui, vec2};

fn plain(icon: &str, color: [u8; 3]) -> Look {
    Look { label: String::new(), icon: icon.into(), color: Color(color), text_color: Color([255; 3]), dim: false }
}

impl App {
    /// Eine Zeile, die sich auf das Geraet ziehen laesst
    fn item(&mut self, ui: &mut Ui, icon: &Look, text: &str, load: Load) {
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::drag());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
        b.dnd_set_drag_payload(load);
        ui.painter().rect_filled(r, 7.0, if b.hovered() { look::RAISED } else { look::BACK });
        if let Some(t) = self.icon(ui.ctx(), icon, 48) {
            egui::Image::new((t.id(), vec2(20.0, 20.0))).paint_at(ui, egui::Rect::from_center_size(r.left_center() + vec2(18.0, 0.0), vec2(20.0, 20.0)));
        }
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), egui::FontId::proportional(13.5), look::TEXT);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 66.0);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(r.left_center() + vec2(38.0, -g.size().y / 2.0), g, look::TEXT);
        ui.painter().text(r.right_center() - vec2(14.0, 0.0), egui::Align2::CENTER_CENTER, sym::GRIP, egui::FontId::proportional(15.0), look::SOFT);
        b.on_hover_and_drag_cursor(CursorIcon::Grab);
    }

    pub(super) fn sources(&mut self, ui: &mut Ui) {
        ui.heading("Audioquellen");
        ui.label(soft("Auf einen Regler ziehen: Lautstärke. Auf eine Taste ziehen: stumm schalten."));
        let audio = self.audio.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            card(ui, |ui| {
                heading(ui, "Spielt gerade Ton ab");
                if audio.apps.is_empty() {
                    ui.label(soft("Gerade ist nichts zu hören. Starte ein Programm mit Ton, dann erscheint es hier."));
                }
                for a in &audio.apps {
                    ui.push_id(a.index, |ui| {
                        let name = a.names.first().cloned().unwrap_or_default();
                        let icon = if let Some(p) = super::apps::find(&self.programs, &a.names) { p.icon_text() } else if a.icon.is_empty() { name.chars().take(1).collect::<String>().to_uppercase() } else { format!("app:{}", a.icon) };
                        self.item(ui, &plain(&icon, [0x50, 0x60, 0x80]), &name, Load::Target { target: Target::App(name.clone()), label: name.clone(), icon: icon.clone() });
                        ui.horizontal(|ui| {
                            let t = Target::App(name.clone());
                            if ui.button(RichText::new(if a.muted { sym::MUTED } else { sym::SOUND }).color(if a.muted { look::WARN } else { look::TEXT })).clicked() {
                                self.client.send(Command::Mute(t.clone(), !a.muted));
                            }
                            let mut v = a.volume as f32 / FULL as f32 * 100.0;
                            ui.spacing_mut().slider_width = 80.0;
                            if ui.add(Slider::new(&mut v, 0.0..=100.0).show_value(false)).changed() {
                                self.client.send(Command::Volume(t, (v * 100.0) as i32));
                            }
                            let now = audio.sinks.iter().find(|s| s.index == a.sink);
                            ComboBox::from_id_salt("ausgang").width(ui.available_width()).truncate().selected_text(now.map_or("", |s| short(&s.title))).show_ui(ui, |ui| {
                                for s in audio.sinks.iter().filter(|s| !raw(&s.name)) {
                                    if ui.selectable_label(s.index == a.sink, short(&s.title)).clicked() {
                                        self.client.send(Command::MoveApp(a.index, s.name.clone()));
                                    }
                                }
                            });
                        });
                        if let Some(dest) = now_channel(&audio, a.sink) {
                            let rule = name.to_lowercase();
                            let fixed = self.cfg.routing.get(&rule) == Some(&dest);
                            let mut on = fixed;
                            ui.checkbox(&mut on, soft(format!("Immer über {}", dest)));
                            if on && !fixed { self.cfg.routing.insert(rule, dest); } else if !on && fixed { self.cfg.routing.remove(&rule); }
                        }
                        ui.add_space(4.0);
                    });
                }
            });
            card(ui, |ui| {
                heading(ui, "Kanäle des Geräts");
                const LOOK: [(&str, [u8; 3]); 8] = [("XLR", [240, 176, 48]), ("IN", [128, 200, 32]), ("AUX", [48, 176, 160]), ("S", [64, 160, 248]), ("G", [248, 80, 48]), ("M", [80, 208, 96]), ("C", [176, 112, 248]), ("A", [144, 144, 144])];
                for i in [3, 4, 5, 6, 7, 0, 1, 2] {
                    let label = target_name(&Target::Hw(i)).replace("Kanal ", "");
                    self.item(ui, &plain(LOOK[i].0, LOOK[i].1), &label, Load::Target { target: Target::Hw(i), label: label.clone(), icon: LOOK[i].0.into() });
                }
            });
            for (group, list) in super::links::triggers(&self.links) {
                let list: Vec<String> = list.into_iter().filter(|l| super::links::has_level(l)).collect();
                if !list.is_empty() {
                    super::links::fold(ui, group, list.len(), false, |ui| {
                        for l in list {
                            self.item(ui, &plain(super::links::sign(&l), [0x50, 0x60, 0x80]), &super::links::short(&l), super::links::target_load(&l));
                        }
                    });
                }
            }
            card(ui, |ui| {
                heading(ui, "Standardgeräte");
                for (title, list, now, sink) in [("Ausgang", &audio.sinks, &audio.default_sink, true), ("Mikrofon", &audio.sources, &audio.default_source, false)] {
                    ui.label(soft(title));
                    let text = list.iter().find(|n| n.name == *now).map_or("", |n| short(&n.title));
                    ComboBox::from_id_salt(title).width(ui.available_width()).truncate().selected_text(text).show_ui(ui, |ui| {
                        for n in list.iter().filter(|n| !raw(&n.name)) {
                            if ui.selectable_label(n.name == *now, short(&n.title)).clicked() {
                                self.client.send(if sink { Command::DefaultSink(n.name.clone()) } else { Command::DefaultSource(n.name.clone()) });
                            }
                        }
                    });
                }
            });
            card(ui, |ui| {
                heading(ui, "Feste Zuordnung");
                ui.label(soft("Startet das Programm, landet es automatisch auf diesem Kanal."));
                let mut gone = None;
                for (app, dest) in self.cfg.routing.iter_mut() {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(vec2(130.0, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_width(130.0);
                            ui.add(egui::Label::new(app).truncate());
                        });
                        channel_box(ui, app, dest);
                        if ui.button(sym::CLOSE).on_hover_text("Entfernen").clicked() { gone = Some(app.clone()); }
                    });
                }
                if let Some(g) = gone { self.cfg.routing.remove(&g); }
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut self.new_rule).hint_text("Programmname").desired_width(170.0));
                    let name = self.new_rule.trim().to_lowercase();
                    if ui.add_enabled(!name.is_empty(), egui::Button::new(sym::PLUS)).clicked() {
                        self.cfg.routing.entry(name).or_insert("system".into());
                        self.new_rule.clear();
                    }
                });
            });
            ui.add_space(12.0);
        });
    }

    pub(super) fn actions(&mut self, ui: &mut Ui) {
        ui.heading("Aktionen");
        ui.label(soft("Auf eine der vier Tasten ziehen."));
        ui.horizontal(|ui| {
            ui.label(RichText::new(sym::SEARCH).color(look::SOFT));
            ui.add(TextEdit::singleline(&mut self.search).hint_text("Suchen").desired_width(f32::INFINITY));
        });
        let find = self.search.trim().to_lowercase();
        let mic = Target::Source("default".into());
        let mut list: Vec<(&str, String, String, Action)> = vec![
            ("Ton", "Mikrofon stumm".into(), "MIC".into(), Action::ToggleMute(mic)),
            ("Ton", "Alles stumm".into(), "ALL".into(), Action::MuteAll),
            ("Ton", "Lauter".into(), "+".into(), Action::Volume(crate::config::Volume { target: Target::Sink("default".into()), step: Some(5.0), set: None })),
            ("Ton", "Leiser".into(), "−".into(), Action::Volume(crate::config::Volume { target: Target::Sink("default".into()), step: Some(-5.0), set: None })),
        ];
        for (m, icon) in [("play-pause", "▶"), ("next", "»"), ("previous", "«"), ("stop", "■")] {
            list.push(("Medien", media_name(m).into(), icon.into(), Action::Media(m.into())));
        }
        list.push(("Gerät", "Nächste Seite".into(), "→".into(), Action::Page(PageRef::Name("next".into()))));
        for p in &self.cfg.pages {
            list.push(("Gerät", format!("Seite {}", p.name), p.name.chars().take(1).collect(), Action::Page(PageRef::Name(p.name.clone()))));
        }
        list.push(("Gerät", "Display dimmen".into(), "☾".into(), Action::Brightness(-20)));
        list.push(("Eigene", "Befehl starten".into(), ">_".into(), Action::Run("konsole".into())));
        list.push(("Eigene", "Webseite öffnen".into(), "www".into(), Action::Open("https://".into())));
        for p in &self.programs {
            let icon = if p.icon.is_empty() { "?".into() } else { p.icon_text() };
            list.push(("Programme", p.name.clone(), icon, Action::Run(p.exec.clone())));
        }
        list.retain(|i| i.1.to_lowercase().contains(&find));
        let groups = super::links::triggers(&self.links);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (group, items) in &groups {
                let items: Vec<_> = items.iter().filter(|l| super::links::name(l).to_lowercase().contains(&find)).collect();
                if !items.is_empty() {
                    super::links::fold(ui, group, items.len(), !find.is_empty(), |ui| {
                        for l in items {
                            self.item(ui, &plain(super::links::sign(l), [0x50, 0x60, 0x80]), &super::links::short(l), super::links::action_load(l));
                        }
                    });
                }
            }
            if groups.is_empty() {
                super::links::hint(ui);
            }
            if list.is_empty() && !find.is_empty() {
                ui.label(soft("Sonst nichts gefunden."));
            }
            for group in ["Ton", "Medien", "Gerät", "Eigene", "Programme"] {
                let items: Vec<_> = list.iter().filter(|i| i.0 == group).collect();
                if !items.is_empty() {
                    super::links::fold(ui, group, items.len(), !find.is_empty(), |ui| {
                        for (_, name, icon, action) in items {
                            self.item(ui, &plain(icon, [0x50, 0x60, 0x80]), name, Load::Action { action: action.clone(), label: name.clone(), icon: icon.clone() });
                        }
                    });
                }
            }
            ui.add_space(12.0);
        });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui) {
        ui.heading("Einstellungen");
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(620.0);
            card(ui, |ui| {
                heading(ui, "Display");
                line(ui, "Helligkeit", |ui| { ui.add(Slider::new(&mut self.cfg.display.brightness, 1..=100).suffix(" %")); });
                line(ui, "Hintergrund", |ui| {
                    let mut v = self.cfg.display.background.clone();
                    self.background(ui, &mut v, None);
                    self.cfg.display.background = v;
                });
                let page = self.page;
                line(ui, &format!("Auf „{}“", self.cfg.pages[page].name), |ui| {
                    let mut own = self.cfg.pages[page].background.is_some();
                    let was = own;
                    ui.checkbox(&mut own, "eigener Hintergrund");
                    if own != was {
                        self.cfg.pages[page].background = own.then(|| self.cfg.display.background.clone());
                    }
                    if let Some(mut v) = self.cfg.pages[page].background.clone() {
                        self.background(ui, &mut v, Some(page));
                        self.cfg.pages[page].background = Some(v);
                    }
                });
                line(ui, "Schriftgröße", |ui| { ui.add(Slider::new(&mut self.cfg.display.font_size, 6..=16)); });
                line(ui, "Schriftart", |ui| {
                    let f = &mut self.cfg.display.font;
                    ui.label(if f.is_empty() { "DejaVu Sans (eingebaut)" } else { f.rsplit('/').next().unwrap_or("") });
                    if !f.is_empty() && ui.button(sym::CLOSE).clicked() { f.clear(); }
                    if ui.button(format!("{} Datei", sym::FOLDER)).clicked() { self.ask_file(ui.ctx(), "Schrift wählen", &["ttf", "otf"], Note::Font); }
                });
                line(ui, "Skalen", |ui| {
                    for (b, t) in [(false, "Nur aktiver Mix"), (true, "Creator und Audience")] {
                        ui.selectable_value(&mut self.cfg.display.both_mixes, b, t);
                    }
                });
                if !self.cfg.display.both_mixes {
                    ui.label(soft("Eine Skala je Regler, für den Mix, den du hörst. Die Ketten-Taste wirkt dann nicht auf die Regler."));
                }
                line(ui, "Pegel", |ui| {
                    for (m, t) in [(Meter::Db, "Dezibel"), (Meter::Linear, "Linear"), (Meter::Off, "Aus")] {
                        ui.selectable_value(&mut self.cfg.display.meter, m, t);
                    }
                });
            });
            card(ui, |ui| {
                heading(ui, "Tasten");
                line(ui, "Lang ab", |ui| { ui.add(Slider::new(&mut self.cfg.display.hold_ms, 200..=1500).suffix(" ms")); });
                ui.label(soft("Die Tasten rechts am Gerät richtest du im Mixer ein: einfach anklicken."));
            });
            card(ui, |ui| {
                heading(ui, "Dienst und Ton");
                ui.label(if self.live.virtual_mode { "VM-Modus: Der Ton läuft über die Soundkarte der VM." } else { "Der Ton läuft direkt über das Gerät." });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Dienst neu starten").clicked() { self.command_line(ui.ctx(), "systemctl", &["--user", "restart", "stream-xl.service"], "Dienst neu gestartet"); }
                    if ui.button("Tonkanäle neu einrichten").on_hover_text("Der Ton setzt dabei kurz aus").clicked() {
                        self.setup(ui.ctx());
                    }
                    if ui.button("Konfigurationsdatei öffnen").clicked() { self.command_line(ui.ctx(), "xdg-open", &[&self.path.to_string_lossy()], "Geöffnet"); }
                });
            });
            self.update_card(ui);
            card(ui, |ui| {
                heading(ui, "Entwicklermodus");
                ui.checkbox(&mut self.cfg.developer, "Bereich „Entwickler“ in der Leiste zeigen");
                ui.label(soft("Rohwerte, Nachrichten zwischen App und Gerät, Dienstprotokoll und Diagnosedatei."));
            });
            ui.label(soft("Inoffizielles Projekt, nicht von Hercules."));
        });
    }

    fn background(&mut self, ui: &mut Ui, value: &mut String, page: Option<usize>) {
        let colors: Vec<Color> = value.split_whitespace().map_while(|p| p.parse().ok()).collect();
        if let (Some(a), Some(b)) = (colors.first(), colors.last()) {
            let (mut top, mut bottom) = (*a, *b);
            ui.color_edit_button_srgb(&mut top.0).on_hover_text("Oben");
            ui.color_edit_button_srgb(&mut bottom.0).on_hover_text("Unten");
            if (top, bottom) != (*a, *b) {
                *value = format!("{top} {bottom}");
            }
        } else {
            ui.label(value.rsplit('/').next().unwrap_or("").to_string());
            if ui.button("Farbe").clicked() { *value = "#0c1426 #04060c".into(); }
        }
        if ui.button(format!("{} Bild", sym::FOLDER)).clicked() {
            self.ask_file(ui.ctx(), "Hintergrund wählen", &["png", "jpg", "jpeg", "webp", "bmp", "gif"], move |f| Note::Background(page, f));
        }
    }
}

fn line(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(130.0, 30.0), Sense::hover());
        let mut job = egui::text::LayoutJob::simple_singleline(label.into(), egui::FontId::proportional(13.5), look::SOFT);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
        let g = ui.painter().layout_job(job);
        ui.painter().galley(r.left_center() - vec2(0.0, g.size().y / 2.0), g, look::SOFT);
        add(ui);
    });
}

fn short(title: &str) -> &str {
    title.strip_prefix("Hercules ").unwrap_or(title)
}

/// Das rohe 10-Kanal-Geraet ist kein sinnvolles Ziel fuer Programme
fn raw(name: &str) -> bool {
    name.contains("Hercules_Stream_200_XLR")
}

fn now_channel(audio: &crate::audio::Snapshot, sink: u32) -> Option<String> {
    let name = &audio.sinks.iter().find(|s| s.index == sink)?.name;
    name.strip_prefix("hercules.").filter(|n| HARDWARE.contains(n)).map(Into::into)
}

fn channel_box(ui: &mut Ui, id: &str, dest: &mut String) {
    ComboBox::from_id_salt(("kanal", id)).width(90.0).selected_text(dest.clone()).show_ui(ui, |ui| {
        for c in &HARDWARE[3..] {
            ui.selectable_value(dest, c.to_string(), *c);
        }
    });
}
