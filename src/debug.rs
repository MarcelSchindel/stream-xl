//! Einblick fuer den Entwicklermodus. Gesammelt wird nur, solange die Ansicht offen ist.
//! Es wird nur mitgelesen, eigene Befehle an das Geraet gibt es hier bewusst nicht.
use crate::proto;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Zum Geraet geschickt
    Sent,
    /// Am Geraet hat sich etwas geaendert
    Device,
    /// Wie Sent, aber laufend: Pegel und Marken
    Meter,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// Millisekunden seit Start des Dienstes
    pub at: u64,
    pub kind: Kind,
    pub text: String,
    pub hex: String,
    /// Antwortzeit in Mikrosekunden
    pub us: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    /// Letzte Statusantwort, 104 Byte als Hex
    pub raw: String,
    pub entries: Vec<Entry>,
    /// Abfragen je Sekunde, Antwortzeit im Mittel und hoechstens in Mikrosekunden
    pub rate: f32,
    pub mean: u32,
    pub worst: u32,
    pub errors: u32,
    /// Laufzeit des Dienstes in Sekunden
    pub uptime: u64,
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Mitschrift im Geraetezugriff
#[derive(Default)]
pub struct Trace {
    pub entries: Vec<(Duration, Entry)>,
    pub count: u32,
    pub total: u64,
    pub worst: u32,
}

impl Trace {
    pub fn note(&mut self, cmd: u8, body: &[u8], took: Duration, at: Duration) {
        let us = took.as_micros() as u32;
        self.count += 1;
        self.total += us as u64;
        self.worst = self.worst.max(us);
        if cmd != proto::STATUS && self.entries.len() < 400 {
            let (kind, text) = describe(cmd, body);
            let mut head = hex(&body[..body.len().min(64)]);
            if body.len() > 64 {
                head.push_str(&format!(" ... {} Byte", body.len()));
            }
            self.entries.push((at, Entry { at: 0, kind, text, hex: head, us }));
        }
    }
}

fn describe(cmd: u8, body: &[u8]) -> (Kind, String) {
    let w = |i: usize| body.get(i * 4..i * 4 + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let field = w(2) + 1;
    match (cmd, w(1)) {
        (proto::MIXER, 4) => (Kind::Sent, format!("Mixer: stumm, Maske {:04x}, Wert {:04x}", w(6), w(7))),
        (proto::MIXER, 6) => (Kind::Sent, format!("Mixer: Lautstärke {:.1} dB, Maske {:04x}", f32::from_bits(w(5)), w(4))),
        (proto::SLOT, 0x02) => (Kind::Sent, format!("Felder: Ziele {:?}", &body[12..16])),
        (proto::SLOT, 0x0C) => (Kind::Sent, format!("Feld {field}: Farben")),
        (proto::SLOT, 0x20) => (Kind::Meter, format!("Feld {field}: Pegel {} / {}", w(13), w(14))),
        (proto::SLOT, 0x40) => (Kind::Meter, format!("Feld {field}: Marke {}", w(15))),
        (proto::SYSTEM, 1) => (Kind::Sent, format!("Lichter: Maske {:05x}, Wert {:05x}", w(2), w(3))),
        (proto::SYSTEM, 2) => (Kind::Sent, format!("Helligkeit {} %", w(5))),
        (proto::ICON, _) => (Kind::Sent, "Symbol oder Text".into()),
        (proto::SCREEN, _) => (Kind::Sent, "Hintergrund".into()),
        (c, n) => (Kind::Sent, format!("Befehl {c:#04x}, {n:#04x}")),
    }
}

const CHANNELS: [&str; 8] = ["Mikrofon", "Line In", "Aux In", "System", "Game", "Music", "Chat", "Aux"];

/// Was sich zwischen zwei Statusantworten getan hat
pub fn changes(old: &proto::Status, new: &proto::Status) -> Vec<String> {
    let mut out = vec![];
    for (bit, name) in names() {
        if (old.buttons ^ new.buttons) & bit != 0 {
            out.push(format!("{name} {}", if new.buttons & bit != 0 { "gedrückt" } else { "losgelassen" }));
        }
    }
    for i in 0..4 {
        let d = new.knobs[i].wrapping_sub(old.knobs[i]);
        if d != 0 {
            out.push(format!("Regler {} gedreht: {d:+}", i + 1));
        }
    }
    for i in 0..16 {
        if (old.mixer[i] - new.mixer[i]).abs() > 0.5 {
            out.push(format!("{} {}: {:.0} -> {:.0}", CHANNELS[i % 8], if i < 8 { "Creator" } else { "Audience" }, old.mixer[i], new.mixer[i]));
        }
    }
    if (old.headphone - new.headphone).abs() > 0.5 {
        out.push(format!("Kopfhörer: {:.0} -> {:.0}", old.headphone, new.headphone));
    }
    if old.muted != new.muted {
        out.push(format!("Stumm: {:04x} -> {:04x}", old.muted, new.muted));
    }
    if old.route != new.route {
        out.push(format!("Mix-Bytes: {} -> {}", hex(&old.route), hex(&new.route)));
    }
    out
}

pub fn names() -> Vec<(u32, String)> {
    let mut all: Vec<_> = (0..4).flat_map(|i| [(proto::KEY_BITS[i], format!("Taste {}", i + 1)), (proto::KNOB_BITS[i], format!("Regler {}", i + 1))]).collect();
    all.extend(["Stumm", "Seite", "Creator/Audience", "Kette", "Großer Regler"].iter().zip(proto::EXTRA_BITS).map(|(n, (_, bit))| (bit, n.to_string())));
    all
}

/// Entfernt Seriennummer, Netzadressen und den Namen des persoenlichen Ordners
pub fn mask(text: &str, home: &str) -> String {
    const NODE: &str = "Hercules_Stream_200_XLR_";
    let mut parts = text.split(NODE);
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts {
        let end = p.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(p.len());
        out.push_str(NODE);
        out.push('X');
        out.push_str(&p[end..]);
    }
    if home.len() > 1 {
        out = out.replace(home, "~");
    }
    let mut clean = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(i) = rest.find(|c: char| c.is_ascii_digit()) {
        let len = rest[i..].find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len() - i);
        let word = &rest[i..i + len];
        clean.push_str(&rest[..i]);
        let ip = word.trim_end_matches('.').split('.').collect::<Vec<_>>();
        clean.push_str(if ip.len() == 4 && ip.iter().all(|n| n.parse::<u8>().is_ok()) { "x.x.x.x" } else { word });
        rest = &rest[i + len..];
    }
    clean + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_private_left() {
        let t = mask("alsa_output.usb-Hercules_Hercules_Stream_200_XLR_AB12CD-00.pro /home/eva/x ws://10.10.1.14:8123 Version 0.5.2, 7000.0", "/home/eva");
        assert_eq!(t, "alsa_output.usb-Hercules_Hercules_Stream_200_XLR_X-00.pro ~/x ws://x.x.x.x:8123 Version 0.5.2, 7000.0");
    }

    #[test]
    fn names_commands() {
        assert_eq!(describe(proto::MIXER, &proto::volume(1 << 3, 10000, false)).1, "Mixer: Lautstärke 0.0 dB, Maske 0008");
        assert_eq!(describe(proto::SLOT, &proto::level(1, 5, 6)), (Kind::Meter, "Feld 2: Pegel 5 / 6".to_string()));
    }
}
