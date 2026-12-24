//! Der Dienst: verbindet Geraet, Ton und Oberflaeche
use crate::audio::{Audio, Snapshot, Tap};
use crate::config::{self, Action, Actions, Config, Look, Meter, Target};
use crate::debug::{self, Entry, Kind, Report, Trace};
use crate::device::Device;
use crate::links::Links;
use crate::ipc::{Command, Event, Live, Server};
use crate::paint::{self, Painter};
use crate::proto::{self, BAR_FULL, EXTRA_BITS, FULL, HARDWARE, KEY_BITS, KNOB_BITS, NO_TARGET, Status};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// Anzeigebereich der Pegel in Dezibel
const BAR_RANGE: f32 = 50.0;
/// Zaehlschritte je Rastung bei Reglern mit eigener Aktion
const NOTCH: i32 = 12;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Button {
    Key(usize),
    Knob(usize),
    Extra(usize),
}

/// Was auf dem Geraet gerade zu sehen ist. Gesendet werden nur Unterschiede.
#[derive(Default)]
struct Shown {
    knob: [Option<(Look, bool)>; 4],
    key: [Option<Look>; 4],
    marker: [Option<i32>; 4],
    level: [Option<[u8; 2]>; 4],
    lights: Option<u32>,
}

struct Service {
    cfg: Config,
    path: PathBuf,
    dev: Option<Device>,
    audio: Audio,
    links: Links,
    virtual_mode: bool,
    painter: Painter,
    page: usize,
    now: Status,
    last: Status,
    snap: Snapshot,
    snap_version: u64,
    shown: Shown,
    held: HashMap<Button, Instant>,
    turn: [i32; 4],
    brightness: i64,
    mute_before: Option<u16>,
    sinks_before: Vec<(usize, bool)>,
    later: Vec<(Instant, Actions)>,
    screens: HashMap<String, Vec<u8>>,
    levels: [[u8; 2]; 4],
    other_levels: [[u8; 2]; 4],
    taps: HashSet<Tap>,
    error: Option<String>,
    linked: bool,
    own_change: Option<Instant>,
    start: Instant,
    /// Entwicklermodus: mitschreiben bis
    debug_until: Option<Instant>,
    debug_sent: Instant,
    events: Vec<Entry>,
    losses: u32,
}


impl Service {
    fn send(&mut self, cmd: u8, body: Vec<u8>) -> io::Result<()> {
        match &mut self.dev {
            Some(d) => d.request(cmd, &body).map(drop),
            None => Ok(()),
        }
    }

    // ------------------------------------------------------------ Ziele
    /// In der VM laufen die Ausgaenge ueber PipeWire statt ueber die Hardware
    fn resolve(&self, target: &Target) -> Target {
        match target {
            Target::Hw(i) if self.virtual_mode && *i >= 3 => Target::Sink(format!("hercules.{}", HARDWARE[*i])),
            t => t.clone(),
        }
    }

    fn code(&self, i: usize) -> u8 {
        let knob = &self.cfg.pages[self.page].knobs[i];
        match knob.code() {
            // Fuer eigene Ziele zeichnet das Geraet nur eine Skala, fuer seine Kanaele zwei
            c if c < NO_TARGET && (!self.cfg.display.both_mixes || !matches!(self.resolve(&knob.target), Target::Hw(_))) => NO_TARGET,
            c => c,
        }
    }

    fn get(&self, target: &Target) -> Option<(i32, bool)> {
        match self.resolve(target) {
            Target::None => None,
            Target::Hw(i) => self.dev.as_ref().map(|_| self.channel(i, self.now.mix)),
            Target::Link(l) => self.links.get(&l).map(|v| (v.volume, v.off)),
            t => self.audio.get(&t),
        }
    }

    /// Lautstaerke und stumm eines Geraetekanals in einem der beiden Mixe
    fn channel(&self, i: usize, mix: usize) -> (i32, bool) {
        let i = i + 8 * mix;
        (self.now.mixer[i].round() as i32, self.now.muted >> i & 1 == 1)
    }

    fn set_channel(&mut self, i: usize, mix: usize, value: i32) -> io::Result<()> {
        let (_, muted) = self.channel(i, mix);
        self.own_change = Some(Instant::now());
        self.send(proto::MIXER, proto::volume(1 << (i + 8 * mix), value.clamp(0, FULL), muted))
    }

    /// Die Kette meldet das Geraet nicht, sie laesst sich aber daran erkennen, was ein Regler bewegt
    fn notice_link(&mut self, i: usize) {
        if self.own_change.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        let moved = |mix: usize| (self.now.mixer[i + 8 * mix] - self.last.mixer[i + 8 * mix]).abs() > 0.5;
        let other = self.now.mixer[i + 8 * (1 - self.now.mix)];
        if moved(0) && moved(1) {
            self.linked = true;
        } else if (moved(0) || moved(1)) && other > 0.5 && other < FULL as f32 - 0.5 {
            self.linked = false;
        }
    }

    /// Zustand fuer Tasten: stumm, laeuft, ausgewaehlt, eingeschaltet
    fn active(&self, target: &Target) -> bool {
        match target {
            Target::Link(l) => self.links.get(l).is_some_and(|v| v.active),
            t => self.get(t).is_some_and(|s| s.1),
        }
    }

    fn set_mute(&mut self, target: &Target, on: bool) -> io::Result<()> {
        match self.resolve(target) {
            Target::None => Ok(()),
            Target::Hw(i) => {
                let mask = 0x101 << i; // Creator- und Audience-Mix
                self.send(proto::MIXER, proto::mute(mask, if on { mask } else { 0 }))
            }
            Target::Link(l) => {
                self.links.set_off(&l, on);
                Ok(())
            }
            t => {
                self.audio.set_mute(&t, on);
                Ok(())
            }
        }
    }

    fn set_volume(&mut self, target: &Target, value: i32) -> io::Result<()> {
        if self.get(target).is_none() {
            return Ok(());
        }
        let value = value.clamp(0, FULL);
        match self.resolve(target) {
            Target::Hw(i) => {
                let mix = self.now.mix;
                let step = value - self.channel(i, mix).0;
                self.set_channel(i, mix, value)?;
                if self.linked {
                    let other = self.channel(i, 1 - mix).0;
                    self.set_channel(i, 1 - mix, other + step)?;
                }
                Ok(())
            }
            Target::Link(l) => {
                self.links.set_volume(&l, value);
                Ok(())
            }
            t => {
                self.audio.set_volume(&t, value);
                Ok(())
            }
        }
    }

    // ------------------------------------------------------------ Aktionen
    fn perform(&mut self, actions: &Actions) -> io::Result<()> {
        for (i, action) in actions.0.iter().enumerate() {
            match action {
                Action::Wait(s) => {
                    self.later.push((Instant::now() + Duration::from_secs_f64(*s), Actions(actions.0[i + 1..].to_vec())));
                    return Ok(());
                }
                Action::Run(cmd) => launch(&["sh", "-c", cmd]),
                Action::Open(what) => launch(&["xdg-open", &config::expand(what).to_string_lossy()]),
                Action::Media(m) => launch(&["playerctl", m]),
                Action::Link(l) => self.links.trigger(l),
                Action::MuteAll => self.toggle_all()?,
                Action::Mute(t) => self.set_mute(t, true)?,
                Action::Unmute(t) => self.set_mute(t, false)?,
                Action::ToggleMute(t) => {
                    if let Some((_, muted)) = self.get(t) {
                        self.set_mute(t, !muted)?;
                    }
                }
                Action::Volume(v) => {
                    if let Some((now, _)) = self.get(&v.target) {
                        let value = v.set.map(|s| s * 100.0).unwrap_or_else(|| now as f64 + v.step.unwrap_or(0.0) * 100.0);
                        self.set_volume(&v.target, value.round() as i32)?;
                    }
                }
                Action::Page(p) => match self.cfg.page_index(p, self.page) {
                    Ok(i) => self.show_page(i, false)?,
                    Err(e) => eprintln!("{e}"),
                },
                Action::Brightness(b) => {
                    let back = *b < 0 && self.brightness == -b;
                    self.brightness = if back { self.cfg.display.brightness } else { b.abs().max(1) };
                    self.send(proto::SYSTEM, proto::brightness(self.brightness as u32))?;
                }
            }
        }
        Ok(())
    }

    fn toggle_all(&mut self) -> io::Result<()> {
        let mute = self.mute_before.is_none();
        let value = self.mute_before.take().unwrap_or(0xFFFF);
        if mute {
            self.mute_before = Some(self.now.muted);
        }
        if self.virtual_mode {
            if mute {
                self.sinks_before = (3..8).map(|i| (i, self.get(&Target::Hw(i)).is_some_and(|s| s.1))).collect();
            }
            for (i, was) in self.sinks_before.clone() {
                self.set_mute(&Target::Hw(i), mute || was)?;
            }
        }
        for bit in 0..16 {
            self.send(proto::MIXER, proto::mute(1 << bit, value as u32 & 1 << bit))?;
        }
        self.lights()
    }

    // ------------------------------------------------------------ Anzeige
    /// Ohne diese Begruessung bleibt das Geraet bei seinem Startbild
    fn wake(&mut self) -> io::Result<()> {
        if let Some(d) = &mut self.dev {
            for _ in 0..20 {
                self.now = d.status()?;
            }
            self.last = self.now.clone();
        }
        self.linked = false;
        self.show_background(0x0A)?;
        self.send(proto::SYSTEM, proto::brightness(self.brightness as u32))?;
        self.show_page(self.page, true)?;
        self.show_background(0x0C)?;
        self.draw()
    }

    fn show_background(&mut self, mode: u32) -> io::Result<()> {
        let value = self.cfg.background(self.page).to_string();
        let data = self.screens.entry(value).or_insert_with_key(|v| paint::encode_screen(&paint::background(v)));
        if let Some(d) = &mut self.dev {
            d.screen(data)?;
            d.request(proto::SCREEN, &proto::show(mode))?;
        }
        Ok(())
    }

    fn show_page(&mut self, page: usize, quiet: bool) -> io::Result<()> {
        let changed = self.cfg.background(self.page) != self.cfg.background(page);
        self.page = page;
        self.shown = Shown::default();
        self.turn = [0; 4];
        if changed && !quiet {
            self.show_background(0x0C)?;
        }
        self.send(proto::SLOT, proto::targets(std::array::from_fn(|i| self.code(i))))?;
        self.draw()
    }

    fn draw_look(&mut self, icon: u32, label: u32, slot: usize, look: &Look) -> io::Result<()> {
        let Some(d) = &mut self.dev else { return Ok(()) };
        d.icon(icon, slot, &paint::encode_icon(&self.painter.icon(look, 32)))?;
        d.icon(label, slot, &paint::encode_label(&self.painter.label(look), look.text_color.0))
    }

    fn draw(&mut self) -> io::Result<()> {
        for i in 0..4 {
            let knob = &self.cfg.pages[self.page].knobs[i];
            let state = self.get(&knob.target);
            let muted = state.is_some_and(|s| s.1);
            if !matches!(&self.shown.knob[i], Some((_, m)) if *m == muted) {
                let look = knob.look(muted);
                self.draw_look(10, 6, i, &look)?;
                for bar in [1, 2] {
                    self.send(proto::SLOT, proto::colors(i, bar, look.color.0, look.color.0))?;
                }
                self.shown.knob[i] = Some((look, muted));
            }
            if self.code(i) == NO_TARGET {
                let value = state.map_or(0, |s| s.0.min(FULL));
                if self.shown.marker[i] != Some(value) {
                    self.send(proto::SLOT, proto::marker(i, value as u32))?;
                    self.shown.marker[i] = Some(value);
                }
            }
            let key = &self.cfg.pages[self.page].keys[i];
            let look = key.look(self.active(&key.state));
            if self.shown.key[i].as_ref() != Some(&look) {
                self.draw_look(9, 5, i, &look)?;
                self.shown.key[i] = Some(look);
            }
        }
        self.lights()
    }

    fn lights(&mut self) -> io::Result<()> {
        let mut value = if self.cfg.pages.len() > 1 { proto::LIGHT_PAGE } else { 0 };
        for (i, key) in self.cfg.pages[self.page].keys.iter().enumerate() {
            value |= (key.lit(self.active(&key.state)) as u32) << i;
        }
        if self.mute_before.is_some() {
            value |= proto::LIGHT_MUTE;
        }
        if self.shown.lights != Some(value) {
            self.send(proto::SYSTEM, proto::lights(proto::LIGHT_KEYS | proto::LIGHT_PAGE | proto::LIGHT_MUTE, value))?;
            self.shown.lights = Some(value);
        }
        Ok(())
    }

    // ------------------------------------------------------------ Pegel
    /// Messpunkte eines Reglers: Punkt, Kanalpaar, Lautstaerke noch einrechnen?
    fn taps_for(&self, target: &Target) -> Vec<(Tap, usize, bool)> {
        match target {
            Target::None | Target::Link(_) => vec![],
            Target::Hw(i) if self.virtual_mode && *i < 3 => vec![],
            Target::Hw(i) if self.virtual_mode => vec![(Tap::Sink(format!("hercules.{}", HARDWARE[*i])), 0, true)],
            Target::Hw(i) if *i >= 3 => vec![(Tap::HardwareOut, i - 3, true)],
            Target::Hw(i) => vec![(Tap::HardwareIn, i + 2, true)],
            Target::App(name) => {
                let Some((first, rest)) = self.snap.apps.iter().filter(|a| a.matches(name)).collect::<Vec<_>>().split_first().map(|(f, r)| (*f, r.to_vec())) else {
                    return vec![];
                };
                std::iter::once(first).chain(rest).take(4).map(|a| (Tap::App(a.index, a.sink), 0, false)).collect()
            }
            Target::Sink(n) => vec![(Tap::Sink(if n == "default" { self.snap.default_sink.clone() } else { n.clone() }), 0, true)],
            Target::Source(n) => vec![(Tap::Source(if n == "default" { self.snap.default_source.clone() } else { n.clone() }), 0, false)],
        }
    }

    fn measure(&mut self, watched: bool) -> io::Result<()> {
        let knobs = self.cfg.pages[self.page].knobs.clone();
        let on = self.cfg.display.meter != Meter::Off && (self.dev.is_some() || watched);
        let points: [Vec<(Tap, usize, bool)>; 4] = std::array::from_fn(|i| if on { self.taps_for(&knobs[i].target) } else { vec![] });
        let taps: HashSet<Tap> = points.iter().flatten().map(|p| p.0.clone()).collect();
        if taps != self.taps {
            self.audio.set_taps(taps.clone());
            self.taps = taps;
        }
        for i in 0..4 {
            let heard = |(volume, muted): (i32, bool)| {
                let part = volume as f32 / FULL as f32;
                let mut peak = [0f32; 2];
                for (tap, pair, scale) in &points[i] {
                    let level = self.audio.level(tap, *pair);
                    // Gemessen wird vor dem Regler, angezeigt wird, was danach zu hoeren ist
                    let gain = match (scale, matches!(tap, Tap::HardwareOut | Tap::HardwareIn)) {
                        (false, _) => 1.0,
                        (true, true) => part * part,
                        (true, false) => part * part * part,
                    };
                    peak = [peak[0].max(level[0] * gain), peak[1].max(level[1] * gain)];
                }
                peak.map(|p| if muted { 0 } else { scale(p, self.cfg.display.meter) })
            };
            let bar = heard(self.get(&knobs[i].target).unwrap_or((FULL, false)));
            let other = match self.resolve(&knobs[i].target) {
                Target::Hw(c) if watched => heard(self.channel(c, 1 - self.now.mix)),
                _ => [0; 2],
            };
            self.other_levels[i] = other;
            self.levels[i] = bar;
            if !knobs[i].target.is_none() && self.shown.level[i] != Some(bar) {
                self.send(proto::SLOT, proto::level(i, bar[0] as u32, bar[1] as u32))?;
                self.shown.level[i] = Some(bar);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ Eingaben
    fn actions(&self, b: Button) -> (Actions, Actions) {
        let page = &self.cfg.pages[self.page];
        match b {
            Button::Key(i) => (page.keys[i].press.clone(), page.keys[i].hold.clone()),
            Button::Knob(i) => (page.knobs[i].press(), page.knobs[i].hold.clone()),
            Button::Extra(i) => (self.cfg.button(EXTRA_BITS[i].0), self.cfg.button(&format!("{}_hold", EXTRA_BITS[i].0))),
        }
    }

    fn inputs(&mut self) -> io::Result<()> {
        let changed = self.now.buttons ^ self.last.buttons;
        let delta: [i32; 4] = std::array::from_fn(|i| self.now.knobs[i].wrapping_sub(self.last.knobs[i]) as i32);
        if changed != 0 {
            let all = (0..4).flat_map(|i| [(KEY_BITS[i], Button::Key(i)), (KNOB_BITS[i], Button::Knob(i))]);
            let all: Vec<_> = all.chain((0..5).map(|i| (EXTRA_BITS[i].1, Button::Extra(i)))).collect();
            for (bit, button) in all.into_iter().filter(|(bit, _)| changed & bit != 0) {
                let (press, hold) = self.actions(button);
                if self.now.buttons & bit == 0 {
                    if self.held.remove(&button).is_some() {
                        self.perform(&press)?;
                    }
                } else if hold.0.is_empty() {
                    self.perform(&press)?;
                } else {
                    self.held.insert(button, Instant::now() + Duration::from_millis(self.cfg.display.hold_ms as u64));
                }
            }
        }
        let now = Instant::now();
        let due: Vec<Button> = self.held.iter().filter(|(_, at)| **at <= now).map(|(b, _)| *b).collect();
        for button in due {
            self.held.remove(&button);
            let hold = self.actions(button).1;
            self.perform(&hold)?;
        }
        for (i, delta) in delta.into_iter().enumerate().filter(|(_, d)| *d != 0) {
            let knob = self.cfg.pages[self.page].knobs[i].clone();
            if let (Target::Hw(c), true) = (&knob.target, self.code(i) < NO_TARGET) {
                self.notice_link(*c);
            }
            if knob.turns() {
                self.turn[i] += delta;
                while self.turn[i].abs() >= NOTCH {
                    let right = self.turn[i] > 0;
                    self.turn[i] -= if right { NOTCH } else { -NOTCH };
                    self.perform(if right { &knob.right } else { &knob.left })?;
                }
            } else if self.code(i) == NO_TARGET {
                if let Some((value, _)) = self.get(&knob.target) {
                    // Kanaele so fein wie auf der Hardware
                    let step = if matches!(knob.target, Target::Hw(_)) { 0.25 } else { knob.step };
                    self.set_volume(&knob.target, value + (delta as f64 * step * 100.0).round() as i32)?;
                }
            }
        }
        Ok(())
    }

    fn command(&mut self, command: Command) -> io::Result<()> {
        match command {
            Command::Volume(t, v) => self.set_volume(&t, v),
            Command::Mute(t, on) => self.set_mute(&t, on),
            Command::MixVolume(i, mix, v) if i < 8 && mix < 2 && self.dev.is_some() => self.set_channel(i, mix, v),
            Command::MixVolume(..) => Ok(()),
            Command::Page(i) if i < self.cfg.pages.len() && i != self.page => self.show_page(i, false),
            Command::Page(_) => Ok(()),
            Command::MuteAll => self.toggle_all(),
            Command::Do(a) => self.perform(&a),
            Command::MoveApp(app, sink) => { self.audio.move_app(app, sink); Ok(()) }
            Command::DefaultSink(n) => { self.audio.set_default_sink(n); Ok(()) }
            Command::DefaultSource(n) => { self.audio.set_default_source(n); Ok(()) }
            Command::Reload => self.reload(),
            Command::Access => { self.links.reload(); Ok(()) }
            Command::Login(n) => { self.links.login(&n); Ok(()) }
            Command::Debug => { self.debug_until = Some(Instant::now() + Duration::from_secs(3)); Ok(()) }
            Command::Redraw => { self.show_background(0x0C)?; self.show_page(self.page, true) }
        }
    }

    /// Nur neu zeichnen, was sich geaendert hat
    fn reload(&mut self) -> io::Result<()> {
        let new = match Config::load(&self.path) {
            Ok(c) => c,
            Err(e) => {
                if self.error.as_ref() != Some(&e) {
                    eprintln!("Konfiguration nicht uebernommen: {e}");
                }
                self.error = Some(e);
                return Ok(());
            }
        };
        self.error = None;
        if new == self.cfg {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.cfg, new);
        let (old_page, page) = (self.page, self.page.min(self.cfg.pages.len() - 1));
        self.page = page;
        self.audio.set_routing(self.cfg.routing.clone());
        self.links.set_used(self.cfg.links());
        if old.display.brightness != self.cfg.display.brightness {
            self.brightness = self.cfg.display.brightness;
            self.send(proto::SYSTEM, proto::brightness(self.brightness as u32))?;
        }
        let font = old.display.font != self.cfg.display.font || old.display.font_size != self.cfg.display.font_size;
        if font {
            self.painter = Painter::new(&self.cfg.display.font, self.cfg.display.font_size);
        }
        if old.background(old_page) != self.cfg.background(page) {
            self.show_background(0x0C)?;
            return self.show_page(page, true);
        }
        if old.display.both_mixes != self.cfg.display.both_mixes {
            self.linked = false;
            return self.show_page(page, true);
        }
        let (a, b) = (&old.pages[old_page], &self.cfg.pages[page]);
        if old_page != page || font || a.knobs.iter().zip(&b.knobs).any(|(x, y)| x.code() != y.code()) {
            return self.show_page(page, true);
        }
        for i in 0..4 {
            let muted = self.shown.knob[i].as_ref().is_some_and(|k| k.1);
            if a.knobs[i].look(muted) != b.knobs[i].look(muted) {
                self.shown.knob[i] = None;
            }
        }
        self.draw()
    }

    fn live(&self) -> Live {
        let page = &self.cfg.pages[self.page];
        Live {
            version: env!("CARGO_PKG_VERSION").into(),
            connected: self.dev.is_some(),
            virtual_mode: self.virtual_mode,
            page: self.page,
            buttons: self.now.buttons,
            mix: self.now.mix,
            channels: std::array::from_fn(|i| self.channel(i, 0)),
            audience: std::array::from_fn(|i| self.channel(i, 1)),
            headphone: self.now.headphone.round() as i32,
            knobs: std::array::from_fn(|i| self.get(&page.knobs[i].target)),
            keys: std::array::from_fn(|i| self.active(&page.keys[i].state)),
            levels: self.levels,
            other_levels: self.other_levels,
            mute_all: self.mute_before.is_some(),
            config_error: self.error.clone(),
        }
    }

    fn event(&mut self, kind: Kind, text: String) {
        if self.events.len() < 400 {
            self.events.push(Entry { at: self.start.elapsed().as_millis() as u64, kind, text, hex: String::new(), us: 0 });
        }
    }

    /// Mitschrift fuer den Entwicklermodus, viermal pro Sekunde
    fn report(&mut self) -> Option<Report> {
        let until = self.debug_until?;
        let trace = self.dev.as_mut().map(|d| d.trace.get_or_insert_with(|| (Trace::default(), self.start)));
        let since = self.debug_sent.elapsed();
        if since < Duration::from_millis(250) {
            return None;
        }
        self.debug_sent = Instant::now();
        let trace = trace.map(|t| std::mem::take(&mut t.0)).unwrap_or_default();
        if Instant::now() > until {
            self.debug_until = None;
            self.events.clear();
            if let Some(d) = &mut self.dev {
                d.trace = None;
            }
            return None;
        }
        let mut entries = std::mem::take(&mut self.events);
        entries.extend(trace.entries.into_iter().map(|(at, e)| Entry { at: at.as_millis() as u64, ..e }));
        entries.sort_by_key(|e| e.at);
        Some(Report {
            raw: self.dev.as_ref().map(|d| debug::hex(&d.raw)).unwrap_or_default(),
            entries,
            rate: trace.count as f32 / since.as_secs_f32(),
            mean: (trace.total / trace.count.max(1) as u64) as u32,
            worst: trace.worst,
            errors: self.losses,
            uptime: self.start.elapsed().as_secs(),
        })
    }

    fn poll(&mut self) -> io::Result<()> {
        if let Some(d) = &mut self.dev {
            let new = d.status()?;
            self.last = std::mem::replace(&mut self.now, new);
            if self.debug_until.is_some() {
                for text in debug::changes(&self.last, &self.now) {
                    self.event(Kind::Device, text);
                }
            }
            self.inputs()?;
        }
        if let Some(s) = self.audio.snapshot(&mut self.snap_version) {
            self.snap = s;
        }
        while let Some(i) = self.later.iter().position(|l| l.0 <= Instant::now()) {
            let next = self.later.swap_remove(i).1;
            self.perform(&next)?;
        }
        self.draw()
    }
}

fn scale(peak: f32, meter: Meter) -> u8 {
    let part = if meter == Meter::Db { 1.0 + 20.0 * peak.max(1e-6).log10() / BAR_RANGE } else { peak };
    (part * BAR_FULL as f32).round().clamp(0.0, BAR_FULL as f32) as u8
}

/// Eigenstaendig starten. Ueber systemd, damit Fenster die aktuelle Desktop-Umgebung kennen.
fn launch(cmd: &[&str]) {
    use std::process::{Command, Stdio};
    let mut c = if std::env::var_os("INVOCATION_ID").is_some() {
        let mut c = Command::new("systemd-run");
        c.args(["--user", "--quiet", "--collect", "--"]).args(cmd);
        c
    } else {
        let mut c = Command::new(cmd[0]);
        c.args(&cmd[1..]);
        c
    };
    match c.stdin(Stdio::null()).spawn() {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("{} laesst sich nicht starten: {e}", cmd[0]),
    }
}

fn stamp(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn run() -> Result<(), String> {
    let path = config::path();
    if !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&path, include_str!("../assets/config.toml")).map_err(|e| e.to_string())?;
    }
    let mut seen = stamp(&path);
    let cfg = Config::load(&path)?;
    let mut server = Server::start().map_err(|e| e.to_string())?;
    let audio = Audio::start().map_err(|e| e.to_string())?;
    audio.set_routing(cfg.routing.clone());
    let virtual_mode = config::is_virtual();
    if virtual_mode {
        println!("VM-Modus: Lautstaerke regelt PipeWire statt der Hardware");
    }
    let mut s = Service {
        painter: Painter::new(&cfg.display.font, cfg.display.font_size),
        brightness: cfg.display.brightness,
        links: Links::start(cfg.links()),
        cfg, path, dev: None, audio, virtual_mode, page: 0, now: Status::default(), last: Status::default(), snap: Snapshot::default(),
        snap_version: 0, shown: Shown::default(), held: HashMap::new(), turn: [0; 4], mute_before: None, sinks_before: vec![], later: vec![],
        screens: HashMap::new(), levels: [[0; 2]; 4], other_levels: [[0; 2]; 4], taps: HashSet::new(), error: None, linked: false, own_change: None,
        start: Instant::now(), debug_until: None, debug_sent: Instant::now(), events: vec![], losses: 0,
    };
    let mut search = Instant::now();
    let mut programs = config::ProgramWatch::new();
    let mut next_level = Instant::now();
    let mut next_file = Instant::now();
    let mut waiting = false;
    let mut sent_audio = 0;
    let mut sent_links = 0;
    let mut sent_live = Live::default();
    loop {
        let now = Instant::now();
        if s.dev.is_none() && now >= search {
            search = now + Duration::from_secs(2);
            match Device::open() {
                Ok(Some(d)) => {
                    s.dev = Some(d);
                    waiting = false;
                    match s.wake() {
                        Ok(()) => {
                            let mix: Vec<String> = s.now.mixer.iter().map(|v| format!("{v:.0}")).collect();
                            println!("Bereit. Mixer {}, Kopfhoerer {:.0}, stumm {:04x}, Mix {:02x?}", mix.join(" "), s.now.headphone, s.now.muted, s.now.route);
                        }
                        Err(e) => lost(&mut s, e),
                    }
                }
                Ok(None) if !waiting => {
                    println!("Warte auf das Geraet ...");
                    waiting = true;
                }
                Ok(None) => {}
                Err(e) if !waiting => {
                    eprintln!("Geraet nicht nutzbar: {e}");
                    waiting = true;
                }
                Err(_) => {}
            }
        }
        let watched = server.has_clients();
        let mut done = s.poll();
        for c in server.commands.try_iter().collect::<Vec<_>>() {
            done = done.and_then(|_| s.command(c));
        }
        if now >= next_file {
            next_file = now + Duration::from_millis(200);
            let new = stamp(&s.path);
            if new.is_some() && new != seen {
                seen = new;
                done = done.and_then(|_| s.reload());
            }
        }
        if programs.changed() {
            // Felder mit Programmsymbol neu zeichnen, falls es das Symbol jetzt gibt
            let named = |l: &Look| l.icon.chars().count() > 3;
            for i in 0..4 {
                if s.shown.knob[i].as_ref().is_some_and(|k| named(&k.0)) { s.shown.knob[i] = None; }
                if s.shown.key[i].as_ref().is_some_and(named) { s.shown.key[i] = None; }
            }
        }
        let tick = now >= next_level;
        if tick {
            next_level = now + Duration::from_millis(if s.virtual_mode { 80 } else { 40 });
            done = done.and_then(|_| s.measure(watched));
        }
        if let Err(e) = done {
            lost(&mut s, e);
        }

        let fresh = server.accept();
        let report = s.report();
        if server.has_clients() {
            if fresh || sent_audio != s.snap_version {
                sent_audio = s.snap_version;
                server.send(&Event::Audio(s.snap.clone()));
            }
            if fresh {
                sent_links = u64::MAX;
            }
            if let Some(info) = s.links.info(&mut sent_links) {
                server.send(&Event::Links(info));
            }
            if let Some(r) = report {
                server.send(&Event::Debug(r));
            }
            let live = s.live();
            if fresh || live != sent_live {
                server.send(&Event::Live(live.clone()));
                sent_live = live;
            }
        }
        // Ohne Geraet und ohne Zuschauer reicht ein ruhiger Takt
        std::thread::sleep(Duration::from_millis(if s.dev.is_some() || watched { 20 } else { 250 }));
    }
}

fn lost(s: &mut Service, e: io::Error) {
    if s.dev.take().is_some() {
        eprintln!("Verbindung verloren: {e}");
        s.losses += 1;
        s.event(Kind::Error, format!("Verbindung verloren: {e}"));
    }
    s.held.clear();
    s.shown = Shown::default();
    s.mute_before = None;
}
