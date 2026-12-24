//! config.toml lesen, pruefen und schreiben
use crate::proto::{EMPTY, HARDWARE, NO_TARGET, Rgb};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _, ser::SerializeSeq};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{Duration, Instant, SystemTime};

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

pub fn base_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".config"))
}

pub fn path() -> PathBuf {
    base_dir().join("hercules-stream/config.toml")
}

/// Im VM-Modus laeuft der Ton an der Hardware vorbei
pub fn is_virtual() -> bool {
    base_dir().join("wireplumber/wireplumber.conf.d/60-hercules-vm.conf").is_file()
}

pub fn expand(text: &str) -> PathBuf {
    match text.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => text.into(),
    }
}

/// Ordner mit den Startmenue-Eintraegen
pub fn program_dirs() -> [PathBuf; 4] {
    [
        home().join(".local/share/applications"),
        home().join(".local/share/flatpak/exports/share/applications"),
        "/var/lib/flatpak/exports/share/applications".into(),
        "/usr/share/applications".into(),
    ]
}

/// Bemerkt, wenn Programme dazukommen oder verschwinden
pub struct ProgramWatch {
    stamps: Vec<Option<SystemTime>>,
    next: Instant,
    /// Symbole kommen beim Installieren oft erst nach dem Eintrag, deshalb mehrmals nachsehen
    again: Vec<Instant>,
}

impl ProgramWatch {
    pub const EVERY: Duration = Duration::from_secs(2);

    pub fn new() -> Self {
        Self { stamps: Self::look(), next: Instant::now() + Self::EVERY, again: vec![] }
    }

    fn look() -> Vec<Option<SystemTime>> {
        program_dirs().iter().map(|d| std::fs::metadata(d).and_then(|m| m.modified()).ok()).collect()
    }

    /// true, wenn Programme und Symbole neu gelesen werden sollten
    pub fn changed(&mut self) -> bool {
        let now = Instant::now();
        if now < self.next {
            return false;
        }
        self.next = now + Self::EVERY;
        let new = Self::look();
        if new != self.stamps {
            self.stamps = new;
            self.again = [3, 10, 30].map(|s| now + Duration::from_secs(s)).to_vec();
            return true;
        }
        let before = self.again.len();
        self.again.retain(|t| *t > now);
        self.again.len() < before
    }
}

// ---------------------------------------------------------------- Farbe
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color(pub Rgb);

impl FromStr for Color {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("Farbe muss wie \"#40a0f8\" aussehen, nicht \"{s}\"");
        let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(bad)?;
        let v = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
        Ok(Self([(v >> 16) as u8, (v >> 8) as u8, v as u8]))
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

// ---------------------------------------------------------------- Ziel
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Target {
    #[default]
    None,
    /// Index in HARDWARE
    Hw(usize),
    App(String),
    Sink(String),
    Source(String),
    /// Eine Verbindung, siehe links/mod.rs
    Link(String),
}

impl Target {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

impl FromStr for Target {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        if s.is_empty() || s == "none" {
            return Ok(Self::None);
        }
        let (kind, name) = s.split_once(':').unwrap_or(("", ""));
        let hw = HARDWARE.iter().position(|h| *h == name);
        match (kind, hw) {
            ("hw", Some(i)) => Ok(Self::Hw(i)),
            ("app", _) if !name.is_empty() => Ok(Self::App(name.into())),
            ("sink", _) if !name.is_empty() => Ok(Self::Sink(name.into())),
            ("source", _) if !name.is_empty() => Ok(Self::Source(name.into())),
            _ if is_link(s) => Ok(Self::Link(s.into())),
            _ => Err(format!(
                "Ziel \"{s}\" unbekannt. Moeglich: hw:{}, app:NAME, sink:default, sink:NAME, source:default, source:NAME, discord:..., obs:..., home:..., none",
                HARDWARE.join("|")
            )),
        }
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::Hw(i) => write!(f, "hw:{}", HARDWARE[*i]),
            Self::App(n) => write!(f, "app:{n}"),
            Self::Sink(n) => write!(f, "sink:{n}"),
            Self::Source(n) => write!(f, "source:{n}"),
            Self::Link(n) => f.write_str(n),
        }
    }
}

pub fn is_link(s: &str) -> bool {
    s.split_once(':').is_some_and(|(n, rest)| crate::links::NAMES.contains(&n) && !rest.is_empty())
}

macro_rules! as_text {
    ($($t:ty),*) => {$(
        impl Serialize for $t {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.collect_str(self) }
        }
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                String::deserialize(d)?.parse().map_err(D::Error::custom)
            }
        }
    )*};
}
as_text!(Color, Target);

// ---------------------------------------------------------------- Aktionen
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PageRef {
    Nr(i64),
    Name(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    pub target: Target,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    MuteAll,
    Run(String),
    Open(String),
    Media(String),
    Mute(Target),
    Unmute(Target),
    ToggleMute(Target),
    Volume(Volume),
    Page(PageRef),
    Brightness(i64),
    Wait(f64),
    /// Bei einer Verbindung etwas ausloesen oder umschalten
    Link(String),
}

pub const MEDIA: [&str; 6] = ["play-pause", "play", "pause", "stop", "next", "previous"];

impl Action {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Run(t) | Self::Open(t) if t.trim().is_empty() => Err("run und open brauchen einen Text".into()),
            Self::Media(m) if !MEDIA.contains(&m.as_str()) => Err(format!("media: moeglich sind {}", MEDIA.join(", "))),
            Self::Volume(v) => match (v.step, v.set) {
                (Some(s), None) if (-100.0..=100.0).contains(&s) => Ok(()),
                (None, Some(s)) if (0.0..=100.0).contains(&s) => Ok(()),
                _ => Err("volume: genau eins von step (-100 bis 100) oder set (0 bis 100) angeben".into()),
            },
            Self::Link(l) if !is_link(l) => Err(format!("link: \"{l}\" ist unbekannt, zum Beispiel obs:record")),
            Self::Brightness(b) if !(-100..=100).contains(b) => Err("brightness: Zahl von -100 bis 100 erwartet".into()),
            Self::Wait(w) if !(0.0..=60.0).contains(w) => Err("wait: Sekunden von 0 bis 60 erwartet".into()),
            _ => Ok(()),
        }
    }
}

/// Eine Aktion, eine Liste davon oder "none"
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actions(pub Vec<Action>);

impl Serialize for Actions {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0.as_slice() {
            [] => s.serialize_str("none"),
            [one] => one.serialize(s),
            many => {
                let mut seq = s.serialize_seq(Some(many.len()))?;
                many.iter().try_for_each(|a| seq.serialize_element(a))?;
                seq.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Actions {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        fn add(value: toml::Value, out: &mut Vec<Action>) -> Result<(), String> {
            match value {
                toml::Value::String(s) if s.is_empty() || s == "none" => Ok(()),
                toml::Value::Array(items) => items.into_iter().try_for_each(|v| add(v, out)),
                one => {
                    let action: Action = one.try_into().map_err(|e: toml::de::Error| format!("Aktion: {}", e.message()))?;
                    action.check()?;
                    out.push(action);
                    Ok(())
                }
            }
        }
        let mut out = Vec::new();
        add(toml::Value::deserialize(d)?, &mut out).map_err(D::Error::custom)?;
        Ok(Self(out))
    }
}

// ---------------------------------------------------------------- Felder
fn yes() -> bool { true }
fn is_yes(v: &bool) -> bool { *v }
fn white() -> Color { Color([0xF8, 0xFC, 0xF8]) }
fn blue() -> Color { Color([0x40, 0xA0, 0xF8]) }
fn gray() -> Color { Color([0x60; 3]) }
fn light_gray() -> Color { Color([0x90; 3]) }
fn half() -> f64 { 0.5 }
fn is_white(c: &Color) -> bool { *c == white() }
fn is_gray(c: &Color) -> bool { *c == gray() }
fn is_half(v: &f64) -> bool { *v == 0.5 }
fn no_text(s: &str) -> bool { s.is_empty() }
fn no_actions(a: &Actions) -> bool { a.0.is_empty() }

/// Symbol, Text und Farbe eines Feldes
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    pub label: String,
    pub icon: String,
    pub color: Color,
    pub text_color: Color,
    /// Bildsymbole grau und blass zeigen, zum Beispiel wenn stumm
    pub dim: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Knob {
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "no_text")]
    pub icon: String,
    #[serde(default = "blue")]
    pub color: Color,
    #[serde(default = "white", skip_serializing_if = "is_white")]
    pub text_color: Color,
    #[serde(default = "gray", skip_serializing_if = "is_gray")]
    pub muted_color: Color,
    #[serde(default, skip_serializing_if = "Target::is_none")]
    pub target: Target,
    /// Prozent je Zaehlschritt
    #[serde(default = "half", skip_serializing_if = "is_half")]
    pub step: f64,
    /// Fehlt es, schaltet Druecken das Ziel stumm
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<Actions>,
    #[serde(default, skip_serializing_if = "no_actions")]
    pub hold: Actions,
    #[serde(default, skip_serializing_if = "no_actions")]
    pub left: Actions,
    #[serde(default, skip_serializing_if = "no_actions")]
    pub right: Actions,
}

impl Default for Knob {
    fn default() -> Self {
        Self {
            label: String::new(), icon: String::new(), color: blue(), text_color: white(), muted_color: gray(),
            target: Target::None, step: 0.5, press: None, hold: Actions::default(), left: Actions::default(), right: Actions::default(),
        }
    }
}

impl Knob {
    pub fn look(&self, muted: bool) -> Look {
        Look { label: self.label.clone(), icon: self.icon.clone(), color: if muted { self.muted_color } else { self.color }, text_color: self.text_color, dim: muted }
    }

    pub fn press(&self) -> Actions {
        match &self.press {
            Some(a) => a.clone(),
            None if self.target.is_none() => Actions::default(),
            None => Actions(vec![Action::ToggleMute(self.target.clone())]),
        }
    }

    /// Dreht der Regler Aktionen statt der Lautstaerke?
    pub fn turns(&self) -> bool {
        !self.left.0.is_empty() || !self.right.0.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Kennzahl des Ziels fuer das Geraet
    pub fn code(&self) -> u8 {
        match self.target {
            Target::Hw(i) if !self.turns() => i as u8,
            _ if self.is_empty() => EMPTY,
            _ => NO_TARGET,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Light {
    #[default]
    Auto,
    On,
    Off,
    State,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "no_text")]
    pub icon: String,
    #[serde(default = "light_gray")]
    pub color: Color,
    #[serde(default = "white", skip_serializing_if = "is_white")]
    pub text_color: Color,
    #[serde(default, skip_serializing_if = "no_actions")]
    pub press: Actions,
    #[serde(default, skip_serializing_if = "no_actions")]
    pub hold: Actions,
    #[serde(default)]
    pub light: Light,
    #[serde(default, skip_serializing_if = "Target::is_none")]
    pub state: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_text_color: Option<Color>,
}

impl Default for Key {
    fn default() -> Self {
        Self {
            label: String::new(), icon: String::new(), color: light_gray(), text_color: white(), press: Actions::default(),
            hold: Actions::default(), light: Light::Auto, state: Target::None, on_label: None, on_icon: None, on_color: None, on_text_color: None,
        }
    }
}

impl Key {
    pub fn look(&self, on: bool) -> Look {
        let off = Look { label: self.label.clone(), icon: self.icon.clone(), color: self.color, text_color: self.text_color, dim: false };
        if !on {
            return off;
        }
        Look {
            label: self.on_label.clone().unwrap_or(off.label),
            icon: self.on_icon.clone().unwrap_or(off.icon),
            color: self.on_color.unwrap_or(off.color),
            text_color: self.on_text_color.unwrap_or(off.text_color),
            // Ohne eigenes Symbol soll man den Zustand trotzdem sehen
            dim: self.on_icon.is_none(),
        }
    }

    pub fn lit(&self, on: bool) -> bool {
        match self.light {
            Light::On => true,
            Light::Off => false,
            Light::State => on,
            Light::Auto => !self.press.0.is_empty() || !self.hold.0.is_empty(),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default, rename = "knob")]
    pub knobs: Vec<Knob>,
    #[serde(default, rename = "key")]
    pub keys: Vec<Key>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Meter {
    #[default]
    Db,
    Linear,
    Off,
}

/// Welcher Mix aktiv ist, wenn das Geraet verbunden wird
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartMix {
    #[default]
    Keep,
    Creator,
    Audience,
}

impl StartMix {
    fn is_keep(&self) -> bool {
        *self == Self::Keep
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Display {
    pub brightness: i64,
    pub background: String,
    pub font: String,
    pub font_size: i64,
    pub meter: Meter,
    pub hold_ms: i64,
    #[serde(skip_serializing_if = "StartMix::is_keep")]
    pub start_mix: StartMix,
}

impl Default for Display {
    fn default() -> Self {
        Self { brightness: 100, background: "#08101c".into(), font: String::new(), font_size: 12, meter: Meter::Db, hold_ms: 500, start_mix: StartMix::Keep }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Darf die App auf GitHub nach neuen Versionen sehen?
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub updates: bool,
    #[serde(default)]
    pub display: Display,
    #[serde(default)]
    pub buttons: BTreeMap<String, Actions>,
    #[serde(default)]
    pub routing: BTreeMap<String, String>,
    #[serde(default, rename = "page")]
    pub pages: Vec<Page>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        // Windows-Editoren stellen gern eine Kennung voran
        let mut cfg: Self = toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        for (nr, page) in cfg.pages.iter_mut().enumerate() {
            if page.knobs.len() > 4 || page.keys.len() > 4 {
                return Err(format!("Seite {}: hoechstens 4 Regler und 4 Tasten", nr + 1));
            }
            page.knobs.resize_with(4, Knob::default);
            page.keys.resize_with(4, Key::default);
            if page.name.is_empty() {
                page.name = (nr + 1).to_string();
            }
        }
        cfg.check()?;
        Ok(cfg)
    }

    pub fn check(&self) -> Result<(), String> {
        let d = &self.display;
        let range = |name: &str, v: i64, lo: i64, hi: i64| {
            if (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("display.{name}: Zahl von {lo} bis {hi} erwartet, nicht {v}")) }
        };
        range("brightness", d.brightness, 1, 100)?;
        range("font_size", d.font_size, 6, 16)?;
        range("hold_ms", d.hold_ms, 200, 3000)?;
        if self.pages.is_empty() {
            return Err("Mindestens eine [[page]] wird gebraucht".into());
        }
        for name in self.buttons.keys() {
            if !BUTTONS.contains(&name.strip_suffix("_hold").unwrap_or(name)) {
                return Err(format!("buttons.{name}: unbekannt. Erlaubt: {} und jeweils NAME_hold", BUTTONS.join(", ")));
            }
        }
        for (nr, page) in self.pages.iter().enumerate() {
            for (i, k) in page.knobs.iter().enumerate() {
                if !(0.05..=20.0).contains(&k.step) {
                    return Err(format!("Seite {}, Regler {}: step von 0.05 bis 20 erwartet", nr + 1, i + 1));
                }
            }
        }
        for action in self.all_actions() {
            action.check()?;
            if let Action::Page(p) = action {
                self.page_index(p, 0)?;
            }
        }
        Ok(())
    }

    /// Alle Verbindungen, die irgendwo vorkommen
    pub fn links(&self) -> std::collections::BTreeSet<String> {
        let targets = self.pages.iter().flat_map(|p| p.knobs.iter().map(|k| &k.target).chain(p.keys.iter().map(|k| &k.state)));
        let actions = self.all_actions().filter_map(|a| match a {
            Action::Link(l) => Some(l.clone()),
            Action::Mute(t) | Action::Unmute(t) | Action::ToggleMute(t) => Some(t.to_string()),
            Action::Volume(v) => Some(v.target.to_string()),
            _ => None,
        });
        targets.map(|t| t.to_string()).chain(actions).filter(|l| is_link(l)).collect()
    }

    fn all_actions(&self) -> impl Iterator<Item = &Action> {
        let fields = self.pages.iter().flat_map(|p| {
            let knobs = p.knobs.iter().flat_map(|k| k.press.iter().chain([&k.hold, &k.left, &k.right]));
            knobs.chain(p.keys.iter().flat_map(|k| [&k.press, &k.hold]))
        });
        fields.chain(self.buttons.values()).flat_map(|a| &a.0)
    }

    pub fn page_index(&self, wanted: &PageRef, current: usize) -> Result<usize, String> {
        let n = self.pages.len();
        let found = match wanted {
            PageRef::Name(s) if s == "next" => Some((current + 1) % n),
            PageRef::Name(s) if s == "previous" => Some((current + n - 1) % n),
            PageRef::Name(s) => self.pages.iter().position(|p| p.name == *s),
            PageRef::Nr(i) => usize::try_from(*i - 1).ok().filter(|i| *i < n),
        };
        found.ok_or_else(|| format!("Seite {wanted:?} gibt es nicht"))
    }

    /// Sondertasten mit ihrer Vorgabe
    pub fn button(&self, name: &str) -> Actions {
        self.buttons.get(name).cloned().unwrap_or_else(|| match name {
            "mute" => Actions(vec![Action::MuteAll]),
            "page" => Actions(vec![Action::Page(PageRef::Name("next".into()))]),
            _ => Actions::default(),
        })
    }

    pub fn background(&self, page: usize) -> &str {
        self.pages[page].background.as_deref().unwrap_or(&self.display.background)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text)
    }

    pub fn to_toml(&self) -> Result<String, String> {
        let body = toml::to_string(self).map_err(|e| e.to_string())?;
        // Gegenprobe: Nur schreiben, was sich auch wieder lesen laesst
        Self::parse(&body)?;
        Ok(format!("# Stream XL - Konfiguration, von der App geschrieben.\n# Alle Moeglichkeiten zeigt config.beispiel.toml\n\n{body}"))
    }

    /// In einem Zug ersetzen, damit der Dienst nie eine halbe Datei sieht
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = self.to_toml()?;
        let fail = |e: std::io::Error| format!("{}: {e}", path.display());
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
        if let Some(dir) = real.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        let temp = real.with_extension("toml.neu");
        std::fs::write(&temp, text).map_err(fail)?;
        std::fs::rename(&temp, &real).map_err(fail)
    }
}

pub const BUTTONS: [&str; 5] = ["mute", "page", "mix", "link", "headphone"];

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE: &str = include_str!("../assets/config.toml");

    #[test]
    fn round_trip() {
        let cfg = Config::parse(EXAMPLE).unwrap();
        assert_eq!(cfg.pages.len(), 2);
        assert_eq!(cfg.pages[0].knobs[1].target, Target::Hw(4));
        assert_eq!(cfg.pages[0].knobs[1].press(), Actions(vec![Action::ToggleMute(Target::Hw(4))]));
        assert_eq!(Config::parse(&cfg.to_toml().unwrap()).unwrap(), cfg);
    }

    #[test]
    fn all_actions() {
        let text = r##"
[[page]]
[[page.key]]
press = [{ run = "a \"b\"" }, { wait = 1 }, { volume = { target = "app:x", step = -5 } }, "mute_all", { page = 1 }, { brightness = -40 }]
hold = { volume = { target = "sink:default", set = 50 } }
"##;
        let cfg = Config::parse(text).unwrap();
        assert_eq!(cfg.pages[0].keys[0].press.0.len(), 6);
        assert_eq!(Config::parse(&cfg.to_toml().unwrap()).unwrap(), cfg);
    }

    #[test]
    fn mistakes_are_reported() {
        for bad in [
            "", "[[page]]\nfoo = 1", "[[page]]\n[[page.knob]]\ntarget = \"hw:gibtsnicht\"", "[[page]]\n[[page.knob]]\ncolor = \"rot\"",
            "[[page]]\n[[page.key]]\npress = { page = \"weg\" }", "[[page]]\n[[page.key]]\npress = { fliegen = 1 }", "[display]\nbrightness = 0\n[[page]]",
            "[[page]]\n[[page.key]]\npress = { volume = { target = \"app:x\" } }", "[buttons]\nxyz = \"none\"\n[[page]]",
            "[[page]]\n[[page.key]]\n[[page.key]]\n[[page.key]]\n[[page.key]]\n[[page.key]]",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }
}
