//! Protokoll der Steuer-Schnittstelle: strikt Anfrage und Antwort.
//! `u32 laenge | 01 | befehl | folge | 00 | daten`

pub const WIDTH: usize = 480;
pub const HEIGHT: usize = 272;
pub const STATUS: u8 = 0x01;
pub const MIXER: u8 = 0x04;
pub const SLOT: u8 = 0x05;
pub const SYSTEM: u8 = 0x06;
pub const ICON: u8 = 0x07;
pub const SCREEN: u8 = 0x08;

pub const FULL: i32 = 10000;
/// Voller Pegelbalken, am Geraet nachgemessen
pub const BAR_FULL: u32 = 255;

pub const HARDWARE: [&str; 8] = ["mic", "linein", "auxin", "system", "game", "music", "chat", "aux"];
pub const NO_TARGET: u8 = 8;
pub const EMPTY: u8 = 9;

pub const KEY_BITS: [u32; 4] = [0x100, 0x200, 0x400, 0x800];
pub const KNOB_BITS: [u32; 4] = [0x10000, 0x20000, 0x40000, 0x80000];
pub const EXTRA_BITS: [(&str, u32); 5] = [("mute", 0x01), ("page", 0x02), ("mix", 0x04), ("link", 0x08), ("headphone", 0x10)];
pub const LIGHT_KEYS: u32 = 0x0F;
pub const LIGHT_PAGE: u32 = 0x8000;
pub const LIGHT_MUTE: u32 = 0x10000;

pub type Rgb = [u8; 3];

pub fn message(cmd: u8, seq: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&(8 + body.len() as u32).to_le_bytes());
    out.extend_from_slice(&[1, cmd, seq, 0]);
    out.extend_from_slice(body);
    out
}

fn words(size: usize, at: &[(usize, u32)]) -> Vec<u8> {
    let mut body = vec![0; size];
    for (i, v) in at {
        body[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    body
}

/// Das Display kennt nur 5/6/5 Bit je Farbe
fn bgr0([r, g, b]: Rgb) -> [u8; 4] {
    [b & 0xF8, g & 0xFC, r & 0xF8, 0]
}

pub fn brightness(percent: u32) -> Vec<u8> {
    words(24, &[(1, 2), (5, percent)])
}

pub fn lights(mask: u32, value: u32) -> Vec<u8> {
    words(24, &[(1, 1), (2, mask), (3, value)])
}

pub fn targets(codes: [u8; 4]) -> Vec<u8> {
    let mut body = words(64, &[(1, 2)]);
    body[12..16].copy_from_slice(&codes);
    body
}

pub fn marker(slot: usize, value: u32) -> Vec<u8> {
    words(64, &[(1, 0x40), (2, slot as u32), (8, 1), (15, value)])
}

/// Pegelbalken links und rechts, 0 bis BAR_FULL
pub fn level(slot: usize, left: u32, right: u32) -> Vec<u8> {
    words(64, &[(1, 0x20), (2, slot as u32), (8, 1), (13, left), (14, right)])
}

pub fn colors(slot: usize, bar: u8, low: Rgb, high: Rgb) -> Vec<u8> {
    let mut body = words(64, &[(1, 0x0C), (2, slot as u32)]);
    body[28..32].copy_from_slice(&[5, 1, 0, 0]);
    body[32..36].copy_from_slice(&[bar, 1, 0, 0]);
    body[36..40].copy_from_slice(&[0x20, 0x20, 0x20, 0]);
    body[40..44].copy_from_slice(&bgr0(low));
    body[44..48].copy_from_slice(&bgr0(high));
    body[48..52].copy_from_slice(&[0xF8, 0xFC, 0xF8, 0]);
    body
}

pub fn show(mode: u32) -> Vec<u8> {
    words(32, &[(1, 0x23), (3, (1024 + WIDTH * HEIGHT) as u32), (6, mode)])
}

pub fn mute(mask: u32, value: u32) -> Vec<u8> {
    words(32, &[(1, 4), (6, mask), (7, value)])
}

/// Waehlt, welchen Mix Kopfhoerer und Regler am Geraet benutzen: 0 Creator, 1 Audience.
/// `other` ist das Nachbarbyte aus dem Status, dessen Bedeutung nicht bekannt ist. Es bleibt, wie es ist.
pub fn active_mix(mix: usize, other: u8) -> Vec<u8> {
    words(32, &[(1, 1), (2, (if mix == 0 { 0x300 } else { 0x200 }) | other as u32)])
}

/// Hardware-Lautstaerke 0 bis FULL, zusammen mit dem Stummzustand
pub fn volume(mask: u32, value: i32, muted: bool) -> Vec<u8> {
    let db = if value <= 0 { -120.0 } else { (40.0 * (value as f64 / FULL as f64).log10()).max(-120.0) };
    words(32, &[(1, 6), (4, mask), (5, (db as f32).to_bits()), (6, mask), (7, if muted { mask } else { 0 })])
}

pub fn screen_chunks(data: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    data.chunks(2008).enumerate().map(|(i, part)| {
        let off = i * 2008;
        let mut body = words(32, &[(1, 9), (3, off as u32), (4, (data.len() - off - part.len()) as u32), (5, part.len() as u32)]);
        body.extend_from_slice(part);
        body
    })
}

pub fn icon_chunks(kind: u32, slot: usize, data: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    data.chunks(2016).enumerate().map(move |(i, part)| {
        let off = i * 2016;
        let mut body = words(24, &[(1, kind), (2, slot as u32), (3, off as u32), (4, (data.len() - off - part.len()) as u32), (5, part.len() as u32)]);
        body.extend_from_slice(part);
        body
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub buttons: u32,
    /// 0-7 Creator-Mix, 8-15 Audience-Mix, jeweils 0 bis FULL
    pub mixer: [f32; 16],
    pub knobs: [i16; 4],
    pub headphone: f32,
    pub muted: u16,
    /// 0 Creator, 1 Audience
    pub mix: usize,
    /// Byte 96 bis 99, davon ist nur das zweite verstanden
    pub route: [u8; 4],
}

impl Status {
    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 104 {
            return None;
        }
        let u32_at = |o: usize| u32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]);
        Some(Self {
            buttons: u32_at(12),
            mixer: std::array::from_fn(|i| f32::from_bits(u32_at(16 + i * 4))),
            headphone: f32::from_bits(u32_at(80)),
            knobs: std::array::from_fn(|i| i16::from_le_bytes([raw[84 + i * 2], raw[85 + i * 2]])),
            muted: u16::from_le_bytes([raw[100], raw[101]]),
            mix: (raw[97] == 2) as usize,
            route: [raw[96], raw[97], raw[98], raw[99]],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/golden.txt stammt aus der Fassung, die am echten Geraet lief
    #[test]
    fn same_bytes_as_proven_version() {
        let text = include_str!("../tests/golden.txt");
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let is = |name: &str, body: &[u8]| {
            let want = text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' ')).unwrap_or_else(|| panic!("{name} fehlt"));
            assert_eq!(hex(body), want, "{name}");
        };
        is("brightness", &brightness(40));
        is("lights", &lights(0x1800f, 0x8005));
        is("targets", &targets([3, 4, 8, 9]));
        is("marker", &marker(2, 7345));
        is("level", &level(3, 200, 17));
        is("colors", &colors(1, 2, [0x40, 0xa0, 0xf8], [0xff, 1, 2]));
        is("show", &show(10));
        is("mute", &mute(0x808, 0x808));
        for (v, m) in [(7000, false), (0, true), (1, false), (10000, true), (3333, false)] {
            is(&format!("volume_{v}_{}", m as u8), &volume(8, v, m));
        }
        let data: Vec<u8> = (0..5000).map(|i| (i * 7) as u8).collect();
        screen_chunks(&data).enumerate().for_each(|(i, c)| is(&format!("screen_{i}"), &c));
        icon_chunks(10, 2, &data).enumerate().for_each(|(i, c)| is(&format!("icon_{i}"), &c));
        is("message", &message(5, 300u32 as u8, b"abc"));
        let mask = image::GrayImage::from_fn(110, 16, |x, y| image::Luma([((y * 110 + x) * 13) as u8]));
        is("label", &crate::paint::encode_label(&mask, [1, 200, 255]));

        let mut raw: Vec<u8> = (0..80).map(|i| (i * 31) as u8).collect();
        raw.extend(5000f32.to_le_bytes());
        raw.extend(0..20u8);
        is("status", &raw);
        let s = Status::parse(&raw).unwrap();
        let values = format!("status_values {} {} {}", s.buttons, s.muted, s.knobs.map(|k| k.to_string()).join(" "));
        assert!(text.contains(&values), "{values}");
        assert_eq!(s.headphone, 5000.0);
        // So schickt es die Windows-App beim Start
        assert_eq!(hex(&active_mix(0, 0)), format!("0000000001000000{}{}", "00030000", "00".repeat(20)));
    }
}
