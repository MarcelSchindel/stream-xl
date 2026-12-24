//! Das Geraet in der Mitte: Live-Pegel, Lautstaerke mit der Maus, Ablegen per Ziehen
use super::{App, Load, Pick, View, look, semi, sym};
use crate::config::{Action, Actions, Key, Knob, Target};
use crate::ipc::Command;
use crate::proto::{EXTRA_BITS, FULL, KEY_BITS, KNOB_BITS};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::f32::consts::PI;

const W: f32 = 540.0;
const H: f32 = 400.0;
const COL: f32 = 94.0;

pub fn color(c: crate::config::Color) -> Color32 {
    Color32::from_rgb(c.0[0], c.0[1], c.0[2])
}

impl App {
    pub(super) fn stage(&mut self, ui: &mut Ui) {
        let space = ui.available_size();
        let z = ((space.x - 8.0) / W).min((space.y - 70.0) / H).clamp(0.6, 1.7);
        let size = vec2(W, H) * z;
        let left = ui.cursor().min + vec2((space.x - size.x) / 2.0, ((space.y - 40.0 - size.y) / 2.0).max(8.0));
        let at = |x: f32, y: f32| left + vec2(x, y) * z;
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), vec2(w, h) * z);
        let p = ui.painter().clone();
        let live = self.live.clone();
        let ctx = ui.ctx().clone();

        let body = rect(0.0, 0.0, W, H);
        p.rect_filled(body.expand(1.5 * z), 26.0 * z, look::LINE);
        p.rect_filled(body, 25.0 * z, Color32::from_rgb(0x17, 0x19, 0x20));

        // ---- Display
        let screen = rect(16.0, 16.0, 4.0 * COL, 213.0);
        let back = self.back(&ctx);
        egui::Image::new((back.id(), screen.size())).corner_radius(8.0 * z).paint_at(ui, screen);
        for i in 0..4 {
            let x = 16.0 + i as f32 * COL;
            let knob = self.cfg.pages[self.page].knobs[i].clone();
            let state = if live.page == self.page { live.knobs[i] } else { None };
            let muted = state.is_some_and(|s| s.1);
            let shown = knob.look(muted);
            let mid = x + COL / 2.0;

            let head = ui.interact(rect(x, 16.0, COL, 44.0), ui.scope_id().with(("kopf", i)), Sense::click_and_drag());
            let meter = ui.interact(rect(x, 60.0, COL, 106.0), ui.scope_id().with(("pegel", i)), Sense::click_and_drag());
            let turn = ui.interact(rect(x + 14.0, 240.0, COL - 28.0, 66.0), ui.scope_id().with(("regler", i)), Sense::click_and_drag());
            head.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Regler {} {}", i + 1, knob.label)));
            head.dnd_set_drag_payload(Load::Knob(i));
            let hovered = head.hovered() || meter.hovered() || turn.hovered();
            if [&head, &meter, &turn].iter().any(|r| r.clicked()) {
                self.choose(Pick::Knob(i));
            }
            if turn.double_clicked() && !knob.target.is_none() {
                self.client.send(Command::Mute(knob.target.clone(), !muted));
            }
            for r in [&head, &meter, &turn] {
                self.accept(r, &p, rect(x + 2.0, 18.0, COL - 4.0, 148.0), z, Pick::Knob(i));
            }

            if self.pick == Some(Pick::Knob(i)) {
                p.rect_filled(rect(x + 2.0, 18.0, COL - 4.0, 150.0), 7.0 * z, Color32::from_white_alpha(14));
                p.rect_stroke(rect(x + 2.0, 18.0, COL - 4.0, 150.0), 7.0 * z, Stroke::new(1.5, look::ACCENT), StrokeKind::Inside);
            } else if hovered {
                p.rect_filled(rect(x + 2.0, 18.0, COL - 4.0, 150.0), 7.0 * z, Color32::from_white_alpha(9));
            }
            if let Some(t) = self.icon(&ctx, &shown, 64) {
                egui::Image::new((t.id(), vec2(25.0, 25.0) * z)).paint_at(ui, rect(mid - 12.5, 22.0, 25.0, 25.0));
            }
            fit(&p, at(mid, 55.0), &shown.label, 10.0 * z, COL * z * 0.94, color(shown.text_color));

            // Lautstaerke: ziehen, Mausrad oder am grossen Regler
            let (top, bottom) = (68.0, 162.0);
            let mut value = state.map(|s| s.0);
            if let Some(now) = value.filter(|_| !knob.target.is_none()) {
                let mut wanted = None;
                if meter.dragged() {
                    if let Some(m) = meter.interact_pointer_pos() {
                        wanted = Some((at(0.0, bottom).y - m.y) / ((bottom - top) * z) * FULL as f32);
                    }
                } else if turn.dragged() {
                    let from = self.drag.as_ref().filter(|d| d.0 == knob.target).map_or(now as f32, |d| d.1);
                    wanted = Some(from - turn.drag_delta().y * 45.0);
                }
                if hovered && !meter.dragged() && !turn.dragged() {
                    let wheel = ui.input(|i| i.smooth_scroll_delta().y);
                    if wheel != 0.0 {
                        let from = self.drag.as_ref().filter(|d| d.0 == knob.target).map_or(now as f32, |d| d.1);
                        wanted = Some(from + wheel * 8.0);
                    }
                }
                if let Some(v) = wanted {
                    let v = v.clamp(0.0, FULL as f32);
                    self.drag = Some((knob.target.clone(), v));
                    self.client.send(Command::Volume(knob.target.clone(), v.round() as i32));
                }
            }
            if let Some((t, v)) = &self.drag {
                if *t == knob.target {
                    value = Some(*v as i32);
                }
            }
            meter.on_hover_cursor(if value.is_some() { CursorIcon::ResizeVertical } else { CursorIcon::PointingHand });

            let empty = knob.is_empty();
            // Wie am Geraet: links und rechts liegen aneinander, mit zwei Mixen steht Creator links und Audience rechts
            let here = live.page == self.page;
            let active = (if here { live.levels[i] } else { [0; 2] }, value, true);
            let scales = match self.mixes(&knob.target) {
                Some(both) => {
                    let other = (if here { live.other_levels[i] } else { [0; 2] }, Some(both[1 - live.mix.min(1)]), false);
                    if live.mix == 0 { vec![(-17.0, active), (17.0, other)] } else { vec![(-17.0, other), (17.0, active)] }
                }
                None => vec![(0.0, active)],
            };
            for (x, (levels, value, active)) in scales.into_iter().filter(|_| !empty) {
                let x = mid + x;
                for (side, dx) in [(0, -10.0), (1, 0.6)] {
                    let bar = rect(x + dx, top, 9.4, bottom - top);
                    p.rect_filled(bar, 1.5 * z, Color32::from_black_alpha(110));
                    let level = levels[side] as f32 / 255.0;
                    let steps = 18;
                    let gap = 1.2 * z;
                    let h = bar.height() / steps as f32;
                    for s in 0..steps {
                        let on = (s as f32 + 0.5) / (steps as f32) < level;
                        let c = if !on { Color32::from_white_alpha(18) } else if s >= steps - 3 { look::WARN } else { color(shown.color) };
                        let y = bar.max.y - (s + 1) as f32 * h;
                        p.rect_filled(Rect::from_min_size(pos2(bar.min.x, y + gap / 2.0), vec2(bar.width(), h - gap)), 0.5 * z, if on && !active { c.gamma_multiply(0.55) } else { c });
                    }
                }
                let Some(v) = value else { continue };
                let part = v.clamp(0, FULL) as f32 / FULL as f32;
                let y = bottom - part * (bottom - top);
                let line = if active { Stroke::new(2.0 * z, Color32::WHITE) } else { Stroke::new(1.5 * z, Color32::from_white_alpha(120)) };
                p.line_segment([at(x - 13.0, y), at(x + 13.0, y)], line);
                if active && (hovered || self.drag.as_ref().is_some_and(|d| d.0 == knob.target)) {
                    let (tx, side) = if x < mid { (x - 15.0, Align2::RIGHT_CENTER) } else { (x + 15.0, Align2::LEFT_CENTER) };
                    p.text(at(tx, y), side, format!("{:.0}", part * 100.0), semi(9.0 * z), Color32::WHITE);
                }
            }
            if empty {
                p.text(at(mid, 112.0), Align2::CENTER_CENTER, sym::PLUS, FontId::proportional(20.0 * z), if hovered { look::TEXT } else { Color32::from_white_alpha(60) });
            }

            // ---- Drehregler darunter
            let c = at(mid, 273.0);
            let pressed = live.buttons & KNOB_BITS[i] != 0;
            let r = if pressed { 23.0 } else { 25.0 } * z;
            p.circle_filled(c, 31.0 * z, Color32::from_rgb(0x0C, 0x0D, 0x11));
            p.circle_filled(c, r, if turn.hovered() { look::RAISED } else { Color32::from_rgb(0x22, 0x25, 0x2E) });
            arc(&p, c, 31.0 * z, 1.0, 2.5 * z, look::LINE);
            if let Some(v) = value {
                arc(&p, c, 31.0 * z, v.clamp(0, FULL) as f32 / FULL as f32, 2.5 * z, if muted { look::SOFT } else { color(knob.color) });
            }
            if muted {
                p.text(c, Align2::CENTER_CENTER, sym::MUTED, FontId::proportional(17.0 * z), look::WARN);
            }
            turn.on_hover_text(if knob.target.is_none() { "Anklicken zum Einrichten" } else { "Ziehen oder Mausrad: Lautstärke\nDoppelklick: stumm\nKlick: einrichten" });

            // ---- Tastenfeld im Display und Taste
            let key = self.cfg.pages[self.page].keys[i].clone();
            let on = live.page == self.page && live.keys[i];
            let shown = key.look(on);
            let cell = ui.interact(rect(x, 170.0, COL, 58.0), ui.scope_id().with(("feld", i)), Sense::click_and_drag());
            let push = ui.interact(rect(x + 8.0, 324.0, COL - 16.0, 56.0), ui.scope_id().with(("taste", i)), Sense::click_and_drag());
            cell.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Taste {} {}", i + 1, key.label)));
            cell.dnd_set_drag_payload(Load::Key(i));
            push.dnd_set_drag_payload(Load::Key(i));
            if cell.clicked() || push.clicked() {
                self.choose(Pick::Key(i));
            }
            let field = rect(x + 2.0, 171.0, COL - 4.0, 56.0);
            for r in [&cell, &push] {
                self.accept(r, &p, field, z, Pick::Key(i));
            }
            let over = cell.hovered() || push.hovered();
            if self.pick == Some(Pick::Key(i)) {
                p.rect_filled(field, 7.0 * z, Color32::from_white_alpha(14));
                p.rect_stroke(field, 7.0 * z, Stroke::new(1.5, look::ACCENT), StrokeKind::Inside);
            } else if over {
                p.rect_filled(field, 7.0 * z, Color32::from_white_alpha(9));
            }
            if i > 0 {
                p.line_segment([at(x, 178.0), at(x, 220.0)], Stroke::new(1.0, Color32::from_white_alpha(30)));
            }
            if let Some(t) = self.icon(&ctx, &shown, 64) {
                egui::Image::new((t.id(), vec2(25.0, 25.0) * z)).paint_at(ui, rect(mid - 12.5, 177.0, 25.0, 25.0));
            }
            fit(&p, at(mid, 213.0), &shown.label, 10.0 * z, COL * z * 0.94, color(shown.text_color));
            if key.is_empty() {
                p.text(at(mid, 199.0), Align2::CENTER_CENTER, sym::PLUS, FontId::proportional(18.0 * z), if over { look::TEXT } else { Color32::from_white_alpha(60) });
            }
            let down = live.buttons & KEY_BITS[i] != 0;
            let cap = rect(x + 8.0, 326.0, COL - 16.0, 52.0);
            p.rect_filled(cap, 9.0 * z, if down { look::ACCENT } else if over { look::RAISED } else { Color32::from_rgb(0x22, 0x25, 0x2E) });
            p.text(cap.center(), Align2::CENTER_CENTER, (i + 1).to_string(), semi(16.0 * z), if down { look::SIDE } else if key.lit(on) { look::TEXT } else { look::SOFT });
            let lamp = Rect::from_center_size(pos2(cap.center().x, cap.max.y - 7.0 * z), vec2(22.0, 2.5) * z);
            p.rect_filled(lamp, 1.0 * z, if key.lit(on) { Color32::WHITE } else { look::LINE });
            for r in [cell, push] {
                r.on_hover_cursor(CursorIcon::PointingHand).context_menu(|ui| {
                    if ui.button("Aktion jetzt ausführen").clicked() { self.client.send(Command::Do(key.press.clone())); ui.close(); }
                    if ui.button("Taste leeren").clicked() { self.page().keys[i] = Key::default(); ui.close(); }
                });
            }
            head.on_hover_cursor(CursorIcon::PointingHand).context_menu(|ui| {
                if ui.button("Regler leeren").clicked() { self.page().knobs[i] = Knob::default(); ui.close(); }
            });
        }
        // Ziehen beendet und Rad steht: wieder den echten Wert zeigen
        if self.drag.is_some() && !ctx.input(|i| i.pointer.any_down() || i.smooth_scroll_delta().y != 0.0) {
            self.drag = None;
        }
        p.rect_filled(rect(16.0, 168.0, 4.0 * COL, 1.0), 0.0, Color32::from_white_alpha(26));

        // ---- rechte Spalte
        let x = 16.0 + 4.0 * COL + 14.0;
        let w = W - x - 16.0;
        for (name, icon, r) in [
            ("mute", sym::MUTED, rect(x, 16.0, w, 50.0)),
            ("link", sym::LINK, rect(x, 74.0, w / 2.0 - 4.0, 50.0)),
            ("page", sym::PAGES, rect(x + w / 2.0 + 4.0, 74.0, w / 2.0 - 4.0, 50.0)),
            ("mix", "", rect(x, 132.0, w, 97.0)),
        ] {
            let b = self.extra(ui, &p, name, r, z);
            if name == "mix" {
                for (nr, icon, text, dx) in [(0, sym::USER, "Creator", -0.25), (1, sym::USERS, "Audience", 0.25)] {
                    let lit = live.connected && live.mix == nr;
                    let c = r.center() + vec2(r.width() * dx, 0.0);
                    p.text(c - vec2(0.0, 7.0 * z), Align2::CENTER_CENTER, icon, FontId::proportional(20.0 * z), if lit { look::ACCENT } else { look::SOFT });
                    p.text(c + vec2(0.0, 13.0 * z), Align2::CENTER_CENTER, text, FontId::proportional(9.0 * z), if lit { look::TEXT } else { look::SOFT });
                }
            } else {
                let lit = name == "mute" && live.mute_all;
                p.text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(20.0 * z), if lit { look::WARN } else { look::TEXT });
            }
            b.on_hover_text(super::inspector::extra_name(name));
        }
        let dial = rect(x, 244.0, w, w);
        let b = self.extra(ui, &p, "headphone", dial, z);
        arc(&p, dial.center(), 49.0 * z, 1.0, 7.0 * z, look::LINE);
        if live.connected {
            arc(&p, dial.center(), 49.0 * z, (live.headphone as f32 / FULL as f32).clamp(0.0, 1.0), 7.0 * z, look::TEXT);
        }
        p.text(dial.center(), Align2::CENTER_CENTER, sym::PHONES, FontId::proportional(24.0 * z), look::TEXT);
        b.on_hover_text(super::inspector::extra_name("headphone"));

        let hint = if self.pick.is_none() { "Feld anklicken zum Einrichten. Programme und Aktionen kannst du aus der Liste links hierher ziehen." } else { "" };
        p.text(pos2(body.center().x, body.max.y + 22.0), Align2::CENTER_CENTER, hint, FontId::proportional(12.5), look::SOFT);
        ui.allocate_space(space);

        // Vorschau am Mauszeiger
        if let (Some(load), Some(pos)) = (egui::DragAndDrop::payload::<Load>(&ctx), ctx.pointer_interact_pos()) {
            let page = &self.cfg.pages[self.page];
            let text = match &*load {
                Load::Target { label, .. } | Load::Action { label, .. } => label.clone(),
                Load::Knob(i) => format!("Regler {} {}", i + 1, page.knobs[*i].label),
                Load::Key(i) => format!("Taste {} {}", i + 1, page.keys[*i].label),
            };
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("ziehen")));
            let g = p.layout_no_wrap(text, semi(13.0), look::TEXT);
            let r = Rect::from_min_size(pos + vec2(14.0, 10.0), g.size() + vec2(18.0, 12.0));
            p.rect(r, 7.0, look::RAISED, Stroke::new(1.0, look::ACCENT), StrokeKind::Inside);
            p.galley(r.min + vec2(9.0, 6.0), g, look::TEXT);
        }
    }

    /// Lautstaerke in Creator und Audience. In der VM gibt es fuer Ausgaenge nur eine.
    pub(super) fn mixes(&self, t: &Target) -> Option<[i32; 2]> {
        match t {
            Target::Hw(i) if self.live.connected && self.cfg.display.both_mixes && !(self.live.virtual_mode && *i >= 3) => Some([self.live.channels[*i].0, self.live.audience[*i].0]),
            _ => None,
        }
    }

    fn extra(&mut self, ui: &mut Ui, p: &egui::Painter, name: &'static str, r: Rect, z: f32) -> Response {
        let b = ui.interact(r, ui.scope_id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, super::inspector::extra_name(name)));
        if b.clicked() {
            self.choose(Pick::Extra(name));
        }
        let down = EXTRA_BITS.iter().any(|e| e.0 == name && self.live.buttons & e.1 != 0);
        let fill = if down { Color32::from_rgb(0x1D, 0x6E, 0x66) } else if b.hovered() { look::RAISED } else { Color32::from_rgb(0x22, 0x25, 0x2E) };
        if name == "headphone" {
            p.circle_filled(r.center(), 43.0 * z, fill);
            if self.pick == Some(Pick::Extra(name)) {
                p.circle_stroke(r.center(), 41.0 * z, Stroke::new(1.5, look::ACCENT));
            }
        } else {
            p.rect_filled(r, 9.0 * z, fill);
            if self.pick == Some(Pick::Extra(name)) {
                p.rect_stroke(r, 9.0 * z, Stroke::new(1.5, look::ACCENT), StrokeKind::Inside);
            }
        }
        b
    }

    /// Ablegen auf einem Regler oder einer Taste
    fn accept(&mut self, r: &Response, p: &egui::Painter, mark: Rect, z: f32, spot: Pick) {
        let fits = |l: &Load| matches!((&spot, l), (Pick::Knob(_), Load::Target { .. } | Load::Knob(_)) | (Pick::Key(_), Load::Action { .. } | Load::Key(_) | Load::Target { .. }));
        if r.dnd_hover_payload::<Load>().is_some_and(|l| fits(&l)) {
            p.rect_stroke(mark, 7.0 * z, Stroke::new(2.5, look::ACCENT), StrokeKind::Inside);
        }
        let Some(load) = r.dnd_release_payload::<Load>().filter(|l| fits(l)) else { return };
        let page = self.page();
        match (&spot, &*load) {
            (Pick::Knob(i), Load::Target { target, label, icon }) => {
                let old = &page.knobs[*i];
                page.knobs[*i] = Knob { label: label.clone(), icon: icon.clone(), target: target.clone(), color: old.color, text_color: old.text_color, ..Knob::default() };
            }
            (Pick::Knob(i), Load::Knob(from)) => page.knobs.swap(*i, *from),
            (Pick::Key(i), Load::Key(from)) => page.keys.swap(*i, *from),
            (Pick::Key(i), Load::Action { action: Action::Link(l), label, icon }) => page.keys[*i] = link_key(l, label, icon),
            (Pick::Key(i), Load::Target { target: Target::Link(l), label, icon }) => page.keys[*i] = link_key(l, label, icon),
            (Pick::Key(i), Load::Action { action, label, icon }) => {
                let old = &page.keys[*i];
                page.keys[*i] = Key { label: label.clone(), icon: icon.clone(), press: Actions(vec![action.clone()]), color: old.color, text_color: old.text_color, ..Key::default() };
            }
            // Eine Tonquelle auf einer Taste wird zur Stummtaste
            (Pick::Key(i), Load::Target { target, label, icon }) => {
                page.keys[*i] = Key {
                    label: label.clone(), icon: icon.clone(), press: Actions(vec![Action::ToggleMute(target.clone())]), state: target.clone(),
                    on_label: Some("Stumm".into()), on_color: Some(crate::config::Color([0xD0, 0x20, 0x20])), ..Key::default()
                };
            }
            _ => {}
        }
        if self.view == View::Mixer {
            self.pick = Some(spot);
        }
    }

    /// Angeklickt: Feld rechts oeffnen und die Liste links schliessen, damit das Geraet gross bleibt
    fn choose(&mut self, pick: Pick) {
        self.view = View::Mixer;
        self.pick = Some(pick);
    }
}

/// Taste fuer eine Verbindung, die ihren Zustand mit Farbe und Licht zeigt
fn link_key(link: &str, label: &str, icon: &str) -> Key {
    let mut key = Key { label: label.into(), icon: icon.into(), press: Actions(vec![Action::Link(link.into())]), ..Key::default() };
    if super::links::has_state(link) {
        let red = link.starts_with("discord:") || link.starts_with("obs:input:") || matches!(link, "obs:record" | "obs:stream");
        key.state = Target::Link(link.into());
        key.on_color = Some(crate::config::Color(if red { [0xD0, 0x20, 0x20] } else { [0x30, 0xB0, 0xA0] }));
        key.light = crate::config::Light::State;
    }
    key
}

/// Text mittig, zu lange werden wie auf dem Geraet gekuerzt
fn fit(p: &egui::Painter, c: Pos2, text: &str, size: f32, width: f32, color: Color32) {
    let font = FontId::new(size, egui::FontFamily::Name("dejavu".into()));
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let g = p.layout_job(job);
    p.galley(c - g.size() / 2.0, g, color);
}

/// Bogen von links unten ueber oben nach rechts unten
fn arc(p: &egui::Painter, c: Pos2, r: f32, part: f32, width: f32, color: Color32) {
    if part <= 0.0 {
        return;
    }
    let (from, span) = (PI * 0.75, PI * 1.5 * part);
    let n = (48.0 * part).ceil() as usize + 1;
    let pts = (0..=n).map(|i| { let a = from + span * i as f32 / n as f32; c + vec2(a.cos(), a.sin()) * r }).collect();
    p.add(egui::Shape::line(pts, Stroke::new(width, color)));
}

pub fn target_name(t: &Target) -> String {
    const NAMES: [&str; 8] = ["Mikrofon", "Line In", "Aux In", "System", "Game", "Music", "Chat", "Aux"];
    match t {
        Target::None => "Nichts".into(),
        Target::Hw(i) => format!("Kanal {}", NAMES[*i]),
        Target::Sink(n) if n == "default" => "Standardausgang".into(),
        Target::Source(n) if n == "default" => "Standardmikrofon".into(),
        Target::Link(l) => super::links::name(l),
        Target::App(n) | Target::Sink(n) | Target::Source(n) => n.clone(),
    }
}
