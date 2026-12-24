//! Entwicklermodus: mitlesen, was zwischen App und Geraet passiert
use super::{App, Note, card, heading, look, semi, soft, sym};
use crate::debug::{self, Entry, Kind, Report};
use crate::ipc::Command;
use crate::proto::HARDWARE;
use eframe::egui::{self, Color32, FontId, RichText, Ui};
use std::time::{Duration, Instant};

const KEEP: usize = 2000;

pub struct Dev {
    asked: Option<Instant>,
    report: Report,
    entries: std::collections::VecDeque<Entry>,
    /// Wann sich welches Byte zuletzt geaendert hat
    bytes: Vec<(u8, Option<Instant>)>,
    paused: bool,
    meters: bool,
    bytes_shown: bool,
    filter: String,
    log: String,
}

impl Default for Dev {
    fn default() -> Self {
        Self { asked: None, report: Report::default(), entries: Default::default(), bytes: vec![], paused: false, meters: false, bytes_shown: false, filter: String::new(), log: String::new() }
    }
}

impl Dev {
    pub fn set_log(&mut self, text: String) {
        self.log = text;
    }

    fn take(&mut self, new: Vec<Report>) {
        for mut r in new {
            let entries = std::mem::take(&mut r.entries);
            if !self.paused {
                self.entries.extend(entries);
                let over = self.entries.len().saturating_sub(KEEP);
                self.entries.drain(..over);
            }
            let raw: Vec<u8> = (0..r.raw.len() / 2).filter_map(|i| u8::from_str_radix(&r.raw[i * 2..i * 2 + 2], 16).ok()).collect();
            if raw.len() == self.bytes.len() {
                // Byte 6 ist die laufende Nummer
                for (i, (b, new)) in self.bytes.iter_mut().zip(raw).enumerate() {
                    if b.0 != new && i != 6 {
                        *b = (new, Some(Instant::now()));
                    }
                }
            } else {
                self.bytes = raw.into_iter().map(|b| (b, None)).collect();
            }
            self.report = r;
        }
    }

    fn line(e: &Entry, hex: bool) -> String {
        let mark = match e.kind { Kind::Device => "<-", Kind::Error => "!!", _ => "->" };
        let mut s = format!("{:>9.3}  {mark} {}", e.at as f64 / 1000.0, e.text);
        if hex && !e.hex.is_empty() {
            s.push_str(&format!("  [{:.1} ms] {}", e.us as f32 / 1000.0, e.hex));
        }
        s
    }
}

fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace().size(12.0)
}

impl App {
    /// Haelt die Mitschrift am Laufen. Ohne diese Bitte hoert der Dienst nach drei Sekunden auf.
    pub(super) fn dev_tick(&mut self, ctx: &egui::Context) {
        if self.dev.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.dev.asked = Some(Instant::now());
            self.client.send(Command::Debug);
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let new = self.client.reports();
        self.dev.take(new);
    }

    pub(super) fn developer(&mut self, ui: &mut Ui) {
        ui.heading("Entwickler");
        egui::ScrollArea::vertical().id_salt("entwickler").auto_shrink(false).show(ui, |ui| {
            card(ui, |ui| self.dev_state(ui));
            card(ui, |ui| self.dev_values(ui));
            card(ui, |ui| self.dev_log(ui));
            card(ui, |ui| self.dev_tools(ui));
        });
    }

    fn dev_state(&mut self, ui: &mut Ui) {
        heading(ui, "Zustand");
        let r = &self.dev.report;
        let up = r.uptime;
        let rows = [
            ("Gerät", if self.live.connected { "verbunden" } else { "nicht verbunden" }.to_string()),
            ("Ton", if self.live.virtual_mode { "über die VM" } else { "direkt über das Gerät" }.into()),
            ("App / Dienst", format!("{} / {}", env!("CARGO_PKG_VERSION"), if self.live.version.is_empty() { "?" } else { &self.live.version })),
            ("Laufzeit", format!("{}:{:02}:{:02}", up / 3600, up / 60 % 60, up % 60)),
            ("Abfragen", format!("{:.0} pro Sekunde", r.rate)),
            ("Antwortzeit", format!("{:.1} ms, höchstens {:.1} ms", r.mean as f32 / 1000.0, r.worst as f32 / 1000.0)),
            ("Abbrüche", r.errors.to_string()),
            ("Tonkanäle", format!("{} Ausgänge, {} Eingänge, {} Programme", self.audio.sinks.len(), self.audio.sources.len(), self.audio.apps.len())),
        ];
        egui::Grid::new("zustand").num_columns(4).spacing([24.0, 6.0]).show(ui, |ui| {
            for (i, (name, value)) in rows.into_iter().enumerate() {
                ui.label(soft(name));
                ui.label(value);
                if i % 2 == 1 { ui.end_row(); }
            }
        });
    }

    fn dev_values(&mut self, ui: &mut Ui) {
        heading(ui, "Werte vom Gerät");
        egui::Grid::new("werte").num_columns(9).spacing([14.0, 4.0]).show(ui, |ui| {
            ui.label("");
            for n in HARDWARE { ui.label(soft(n)); }
            ui.end_row();
            for (name, mix) in [("Creator", &self.live.channels), ("Audience", &self.live.audience)] {
                let on = (name == "Creator") == (self.live.mix == 0);
                ui.label(RichText::new(name).color(if on && self.live.connected { look::ACCENT } else { look::SOFT }));
                for (v, muted) in mix.iter() {
                    ui.label(mono(format!("{v:>5}")).color(if *muted { look::WARN } else { look::TEXT }));
                }
                ui.end_row();
            }
        });
        let held: Vec<String> = debug::names().into_iter().filter(|(b, _)| self.live.buttons & b != 0).map(|n| n.1).collect();
        ui.label(format!("Kopfhörer {}   ·   Gedrückt: {}", self.live.headphone, if held.is_empty() { "nichts".into() } else { held.join(", ") }));
        ui.add_space(4.0);
        ui.label(soft("Statusantwort. Was sich gerade geändert hat, leuchtet auf."));
        for (row, part) in self.dev.bytes.chunks(16).enumerate() {
            let mut job = egui::text::LayoutJob::default();
            let mut add = |t: String, c: Color32| job.append(&t, 0.0, egui::TextFormat::simple(FontId::monospace(12.0), c));
            add(format!("{:>3}  ", row * 16), look::SOFT);
            for (i, (b, at)) in part.iter().enumerate() {
                let fresh = at.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
                add(format!("{b:02x}{}", if i % 4 == 3 { "  " } else { " " }), if fresh { look::ACCENT } else if *b == 0 { Color32::from_white_alpha(60) } else { look::TEXT });
            }
            ui.label(job);
        }
        if self.dev.bytes.is_empty() {
            ui.label(soft("Noch keine Daten. Dafür muss das Gerät verbunden sein."));
        }
    }

    fn dev_log(&mut self, ui: &mut Ui) {
        let d = &mut self.dev;
        let find = d.filter.to_lowercase();
        let shown: Vec<&Entry> = d.entries.iter().filter(|e| (d.meters || e.kind != Kind::Meter) && (find.is_empty() || e.text.to_lowercase().contains(&find))).collect();
        let (mut clear, mut copy) = (false, false);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Nachrichten").font(semi(14.0)));
            if ui.button(if d.paused { "Weiter" } else { "Anhalten" }).clicked() { d.paused = !d.paused; }
            clear = ui.button("Leeren").clicked();
            copy = ui.button("Kopieren").clicked();
            ui.checkbox(&mut d.meters, "Pegel");
            ui.checkbox(&mut d.bytes_shown, "Rohdaten");
            ui.add(egui::TextEdit::singleline(&mut d.filter).hint_text(format!("{} Filtern", sym::SEARCH)).desired_width(130.0));
        });
        egui::ScrollArea::both().id_salt("nachrichten").max_height(240.0).min_scrolled_height(240.0).auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, 16.0, shown.len(), |ui, rows| {
            for e in &shown[rows] {
                let c = match e.kind { Kind::Device => look::ACCENT, Kind::Error => look::WARN, Kind::Meter => look::SOFT, Kind::Sent => look::TEXT };
                ui.add(egui::Label::new(mono(Dev::line(e, d.bytes_shown)).color(c)).extend());
            }
        });
        if copy {
            ui.ctx().copy_text(shown.iter().map(|e| Dev::line(e, true)).collect::<Vec<_>>().join("\n"));
        }
        ui.label(soft("<- vom Gerät     -> zum Gerät"));
        if clear {
            d.entries.clear();
        }
    }

    fn dev_tools(&mut self, ui: &mut Ui) {
        heading(ui, "Werkzeuge");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Display neu zeichnen").clicked() { self.client.send(Command::Redraw); }
            if ui.button("Dienst neu starten").clicked() { self.command_line(ui.ctx(), "systemctl", &["--user", "restart", "stream-xl.service"], "Dienst neu gestartet"); }
            if ui.button("Dienstprotokoll laden").clicked() { self.dev_journal(ui.ctx(), None); }
            if ui.button("Diagnose speichern").on_hover_text("Legt stream-xl-diagnose.txt in deinen persönlichen Ordner").clicked() {
                let head = self.dev_report();
                self.dev_journal(ui.ctx(), Some(head));
            }
        });
        ui.label(soft("Die Diagnose enthält Versionen, Gerätewerte, Nachrichten und das Dienstprotokoll, aber keinen Ton, keine Zugangsdaten und keine Seriennummer. Im Protokoll können Namen deiner Programme stehen."));
        if !self.dev.log.is_empty() {
            ui.add_space(4.0);
            egui::ScrollArea::both().id_salt("protokoll").max_height(220.0).min_scrolled_height(220.0).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                ui.add(egui::Label::new(mono(&self.dev.log)).extend());
            });
        }
    }

    fn dev_report(&self) -> String {
        let r = &self.dev.report;
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        let os = read("/etc/os-release").lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())).unwrap_or_default();
        let mut out = format!(
            "Stream XL {} (Dienst {})\n{os}, Kernel {}\nVerbunden: {}, VM-Modus: {}, Mix: {}\nAbfragen {:.0}/s, Antwort {} us, höchstens {} us, Abbrüche {}, Laufzeit {} s\nKonfiguration: {}\n\nStatus {}\nCreator  {:?}\nAudience {:?}\nKopfhörer {}\n\nAusgänge\n",
            env!("CARGO_PKG_VERSION"), self.live.version, read("/proc/sys/kernel/osrelease").trim(), self.live.connected, self.live.virtual_mode, self.live.mix,
            r.rate, r.mean, r.worst, r.errors, r.uptime, self.broken.as_ref().or(self.live.config_error.as_ref()).map_or("in Ordnung", |e| e), r.raw, self.live.channels, self.live.audience, self.live.headphone,
        );
        for s in &self.audio.sinks { out.push_str(&format!("  {}{}\n", s.name, if s.name == self.audio.default_sink { "  (Standard)" } else { "" })); }
        out.push_str("Eingänge\n");
        for s in &self.audio.sources { out.push_str(&format!("  {}{}\n", s.name, if s.name == self.audio.default_source { "  (Standard)" } else { "" })); }
        out.push_str("\nNachrichten\n");
        for e in self.dev.entries.iter().filter(|e| e.kind != Kind::Meter) { out.push_str(&Dev::line(e, true)); out.push('\n'); }
        out
    }

    /// Protokoll des Dienstes holen und anzeigen, mit `head` stattdessen als Datei ablegen
    fn dev_journal(&self, ctx: &egui::Context, head: Option<String>) {
        let (note, ctx) = (self.note.clone(), ctx.clone());
        std::thread::spawn(move || {
            let log = match std::process::Command::new("journalctl").args(["--user", "-u", "stream-xl.service", "-n", "200", "--no-pager", "--no-hostname", "-o", "short-iso"]).output() {
                Ok(o) => String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).trim().to_string(),
                Err(e) => format!("journalctl: {e}"),
            };
            let home = crate::config::home();
            let log = debug::mask(&log, &home.to_string_lossy());
            let _ = note.send(match head {
                None => Note::Log(log),
                Some(h) => {
                    let file = home.join("stream-xl-diagnose.txt");
                    let text = format!("{}\nDienstprotokoll\n{log}\n", debug::mask(&h, &home.to_string_lossy()));
                    Note::Message(match std::fs::write(&file, text) {
                        Ok(()) => "Gespeichert als stream-xl-diagnose.txt in deinem persönlichen Ordner".into(),
                        Err(e) => format!("Nicht gespeichert: {e}"),
                    })
                }
            });
            ctx.request_repaint();
        });
    }
}
