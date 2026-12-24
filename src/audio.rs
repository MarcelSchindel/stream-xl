//! Anbindung an PipeWire ueber dessen PulseAudio-Schnittstelle, ohne Hilfsprogramme.
//! Ein eigener Faden wartet auf Ereignisse. Der Dienst liest nur den letzten Stand.
use crate::config::Target;
use crate::proto::{FULL, HARDWARE};
use libpulse_binding as pulse;
use pulse::callbacks::ListResult;
use pulse::context::{Context, FlagSet as CtxFlags, State as CtxState, subscribe::{Facility, InterestMaskSet}};
use pulse::def::BufferAttr;
use pulse::mainloop::events::io::FlagSet as IoFlags;
use pulse::mainloop::standard::Mainloop;
use pulse::mainloop::api::Mainloop as _;
use pulse::proplist::{Proplist, properties as prop};
use pulse::sample::{Format, Spec};
use pulse::stream::{FlagSet as StreamFlags, PeekResult, State as StreamState, Stream};
use pulse::time::MicroSeconds;
use pulse::volume::{ChannelVolumes, Volume};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const NODE: &str = "usb-Hercules_Hercules_Stream_200_XLR";
const RATE: u32 = 8000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub index: u32,
    pub name: String,
    pub title: String,
    pub volume: i32,
    pub muted: bool,
    #[serde(skip)]
    channels: u8,
}

/// Ein Programm, das gerade Ton ausgibt
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct App {
    pub index: u32,
    pub names: Vec<String>,
    pub icon: String,
    pub sink: u32,
    pub volume: i32,
    pub muted: bool,
    #[serde(skip)]
    channels: u8,
}

impl App {
    pub fn matches(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.names.iter().any(|n| n.to_lowercase().contains(&name))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub sinks: Vec<Node>,
    pub sources: Vec<Node>,
    pub apps: Vec<App>,
    pub default_sink: String,
    pub default_source: String,
}

/// Woran ein Pegel gemessen wird
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tap {
    /// Alle 10 Kanaele des Geraets, Aus- oder Eingaenge
    HardwareOut,
    HardwareIn,
    Sink(String),
    Source(String),
    App(u32, u32),
}

enum Job {
    Volume(Target, i32),
    Mute(Target, bool),
    Move(u32, String),
    DefaultSink(String),
    DefaultSource(String),
    Routing(BTreeMap<String, String>),
    Taps(HashSet<Tap>),
}

#[derive(Default)]
struct Shared {
    snap: Snapshot,
    version: u64,
    /// Gerade gesetzte Werte, bis der Tondienst sie bestaetigt hat
    volumes: HashMap<Target, (i32, Instant)>,
    mutes: HashMap<Target, (bool, Instant)>,
    levels: HashMap<Tap, (Vec<f32>, Instant)>,
}

#[derive(Clone)]
pub struct Audio {
    shared: Arc<Mutex<Shared>>,
    jobs: mpsc::Sender<Job>,
    wake: Arc<Mutex<UnixStream>>,
}

fn select<'a>(snap: &'a Snapshot, target: &Target) -> (Vec<&'a Node>, Vec<&'a App>) {
    let by_name = |list: &'a [Node], name: &str, default: &str| {
        let name = if name == "default" { default } else { name };
        list.iter().filter(|n| n.name == name).collect()
    };
    match target {
        Target::Sink(n) => (by_name(&snap.sinks, n, &snap.default_sink), vec![]),
        Target::Source(n) => (by_name(&snap.sources, n, &snap.default_source), vec![]),
        Target::App(n) => (vec![], snap.apps.iter().filter(|a| a.matches(n)).collect()),
        _ => (vec![], vec![]),
    }
}

impl Audio {
    pub fn start() -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (wake, woken) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let audio = Self { shared: shared.clone(), jobs: tx, wake: Arc::new(Mutex::new(wake)) };
        std::thread::Builder::new().name("ton".into()).spawn(move || {
            let mut worker = Worker { shared, jobs: rx, woken, routing: BTreeMap::new(), routed: HashSet::new(), taps: HashSet::new() };
            let mut quiet = false;
            loop {
                if let Err(e) = worker.session() {
                    if !quiet {
                        eprintln!("Tondienst: {e}. Neuer Versuch alle 2 Sekunden.");
                    }
                    quiet = true;
                } else {
                    quiet = false;
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        })?;
        Ok(audio)
    }

    fn push(&self, job: Job) {
        let _ = self.jobs.send(job);
        let _ = self.wake.lock().unwrap().write(&[1]);
    }

    pub fn snapshot(&self, known: &mut u64) -> Option<Snapshot> {
        let s = self.shared.lock().unwrap();
        (s.version != *known).then(|| {
            *known = s.version;
            s.snap.clone()
        })
    }

    /// Lautstaerke 0 bis FULL und stumm, oder None, wenn das Ziel gerade fehlt
    pub fn get(&self, target: &Target) -> Option<(i32, bool)> {
        let s = self.shared.lock().unwrap();
        let (nodes, apps) = select(&s.snap, target);
        let values: Vec<(i32, bool)> = nodes.iter().map(|n| (n.volume, n.muted)).chain(apps.iter().map(|a| (a.volume, a.muted))).collect();
        let now = Instant::now();
        let volume = values.iter().map(|v| v.0).max()?;
        let muted = values.iter().all(|v| v.1);
        Some((
            s.volumes.get(target).filter(|v| v.1 > now).map_or(volume, |v| v.0),
            s.mutes.get(target).filter(|v| v.1 > now).map_or(muted, |v| v.0),
        ))
    }

    pub fn set_volume(&self, target: &Target, value: i32) {
        self.shared.lock().unwrap().volumes.insert(target.clone(), (value, Instant::now() + Duration::from_millis(800)));
        self.push(Job::Volume(target.clone(), value));
    }

    pub fn set_mute(&self, target: &Target, muted: bool) {
        self.shared.lock().unwrap().mutes.insert(target.clone(), (muted, Instant::now() + Duration::from_millis(800)));
        self.push(Job::Mute(target.clone(), muted));
    }

    pub fn move_app(&self, app: u32, sink: String) {
        self.push(Job::Move(app, sink));
    }

    pub fn set_default_sink(&self, name: String) {
        self.push(Job::DefaultSink(name));
    }

    pub fn set_default_source(&self, name: String) {
        self.push(Job::DefaultSource(name));
    }

    pub fn set_routing(&self, routing: BTreeMap<String, String>) {
        self.push(Job::Routing(routing));
    }

    pub fn set_taps(&self, taps: HashSet<Tap>) {
        self.push(Job::Taps(taps));
    }

    /// Effektivwert links und rechts, ein voller Sinuston ergibt 1.0
    pub fn level(&self, tap: &Tap, pair: usize) -> [f32; 2] {
        let s = self.shared.lock().unwrap();
        match s.levels.get(tap) {
            Some((v, at)) if at.elapsed() < Duration::from_millis(500) && v.len() >= pair * 2 + 2 => [v[pair * 2], v[pair * 2 + 1]],
            _ => [0.0; 2],
        }
    }
}

struct Worker {
    shared: Arc<Mutex<Shared>>,
    jobs: mpsc::Receiver<Job>,
    woken: UnixStream,
    routing: BTreeMap<String, String>,
    routed: HashSet<u32>,
    taps: HashSet<Tap>,
}

fn volume_of(v: &ChannelVolumes) -> i32 {
    (v.max().0 as f64 / Volume::NORMAL.0 as f64 * FULL as f64).round() as i32
}

fn channel_volumes(channels: u8, value: i32) -> ChannelVolumes {
    let mut cv = ChannelVolumes::default();
    cv.set(channels.max(1), Volume((value as f64 / FULL as f64 * Volume::NORMAL.0 as f64).round() as u32));
    cv
}

impl Worker {
    /// Laeuft, bis die Verbindung abreisst
    fn session(&mut self) -> Result<(), String> {
        let mut main = Mainloop::new().ok_or("kein Speicher")?;
        let mut props = Proplist::new().ok_or("kein Speicher")?;
        let _ = props.set_str(prop::APPLICATION_NAME, "Stream XL");
        let mut ctx = Context::new_with_proplist(&main, "Stream XL", &props).ok_or("kein Speicher")?;
        ctx.connect(None, CtxFlags::NOAUTOSPAWN, None).map_err(|e| format!("{e}"))?;
        loop {
            main.iterate(true).is_success().then_some(()).ok_or("Ereignisschleife beendet")?;
            match ctx.get_state() {
                CtxState::Ready => break,
                CtxState::Failed | CtxState::Terminated => return Err(format!("{}", ctx.errno())),
                _ => {}
            }
        }

        let stale = Rc::new(Cell::new(true));
        let flag = stale.clone();
        ctx.set_subscribe_callback(Some(Box::new(move |what, _, _| {
            if matches!(what, Some(Facility::Sink | Facility::Source | Facility::SinkInput | Facility::Server)) {
                flag.set(true);
            }
        })));
        ctx.subscribe(InterestMaskSet::SINK | InterestMaskSet::SOURCE | InterestMaskSet::SINK_INPUT | InterestMaskSet::SERVER, |_| {});
        // Weckt die Schleife, sobald der Dienst einen Auftrag hat
        let _io = main.new_io_event(self.woken.as_raw_fd(), IoFlags::INPUT, Box::new(|_, _, _| {})).ok_or("kein Weckruf")?;

        let reply: Rc<RefCell<Snapshot>> = Rc::default();
        let open = Rc::new(Cell::new(0u32));
        let mut asked = false;
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut streams: HashMap<Tap, (Stream, u8, Instant)> = HashMap::new();
        let mut failed: HashMap<Tap, Instant> = HashMap::new();
        loop {
            // Mehrere Aenderungen kurz hintereinander zu einer Abfrage zusammenfassen
            let gap = Duration::from_millis(40).saturating_sub(last.elapsed());
            let wait = if stale.get() && !asked { gap.max(Duration::from_millis(1)) } else { Duration::from_millis(1000) };
            main.prepare(Some(MicroSeconds(wait.as_micros() as u64))).map_err(|e| format!("{e}"))?;
            main.poll().map_err(|e| format!("{e}"))?;
            main.dispatch().map_err(|e| format!("{e}"))?;
            if !matches!(ctx.get_state(), CtxState::Ready) {
                *self.shared.lock().unwrap() = Shared { version: self.shared_version() + 1, ..Default::default() };
                return Err("Verbindung verloren".into());
            }
            while self.woken.read(&mut [0; 64]).is_ok_and(|n| n > 0) {}
            self.work(&mut ctx);

            if stale.get() && !asked && last.elapsed() >= Duration::from_millis(40) {
                stale.set(false);
                asked = true;
                last = Instant::now();
                ask(&ctx, &reply, &open);
            }
            if asked && open.get() == 0 {
                asked = false;
                let snap = reply.take();
                self.route(&mut ctx, &snap);
                let mut s = self.shared.lock().unwrap();
                if s.snap != snap {
                    s.snap = snap;
                    s.version += 1;
                }
            }
            self.meters(&mut ctx, &mut streams, &mut failed);
        }
    }

    fn shared_version(&self) -> u64 {
        self.shared.lock().unwrap().version
    }

    fn work(&mut self, ctx: &mut Context) {
        // Beim schnellen Drehen zaehlt nur der letzte Wert je Ziel
        let mut volumes: HashMap<Target, i32> = HashMap::new();
        let mut rest = Vec::new();
        while let Ok(job) = self.jobs.try_recv() {
            match job {
                Job::Volume(t, v) => drop(volumes.insert(t, v)),
                other => rest.push(other),
            }
        }
        let mut intro = ctx.introspect();
        for (target, value) in volumes {
            let s = self.shared.lock().unwrap();
            let (nodes, apps) = select(&s.snap, &target);
            for n in nodes {
                let cv = channel_volumes(n.channels, value);
                match target {
                    Target::Sink(_) => drop(intro.set_sink_volume_by_index(n.index, &cv, None)),
                    _ => drop(intro.set_source_volume_by_index(n.index, &cv, None)),
                }
            }
            for a in apps {
                drop(intro.set_sink_input_volume(a.index, &channel_volumes(a.channels, value), None));
            }
        }
        for job in rest {
            match job {
                Job::Mute(target, on) => {
                    let s = self.shared.lock().unwrap();
                    let (nodes, apps) = select(&s.snap, &target);
                    for n in nodes {
                        match target {
                            Target::Sink(_) => drop(intro.set_sink_mute_by_index(n.index, on, None)),
                            _ => drop(intro.set_source_mute_by_index(n.index, on, None)),
                        }
                    }
                    for a in apps {
                        drop(intro.set_sink_input_mute(a.index, on, None));
                    }
                }
                Job::Move(app, sink) => {
                    // Von Hand umgestellt, die Zuordnung soll das nicht zurueckdrehen
                    self.routed.insert(app);
                    drop(intro.move_sink_input_by_name(app, &sink, None));
                }
                Job::DefaultSink(n) => drop(ctx.set_default_sink(&n, |_| {})),
                Job::DefaultSource(n) => drop(ctx.set_default_source(&n, |_| {})),
                Job::Routing(r) => {
                    if self.routing != r {
                        self.routing = r;
                        self.routed.clear();
                        let snap = self.shared.lock().unwrap().snap.clone();
                        self.route(ctx, &snap);
                    }
                }
                Job::Taps(t) => self.taps = t,
                Job::Volume(..) => unreachable!(),
            }
        }
    }

    /// Programme einmal je Tonstrom auf ihren Kanal legen
    fn route(&mut self, ctx: &mut Context, snap: &Snapshot) {
        for app in &snap.apps {
            if self.routed.contains(&app.index) {
                continue;
            }
            let Some((_, dest)) = self.routing.iter().find(|(name, _)| app.matches(name)) else { continue };
            let sink = if HARDWARE.contains(&dest.as_str()) { format!("hercules.{dest}") } else { dest.clone() };
            if let Some(node) = snap.sinks.iter().find(|s| s.name == sink) {
                if app.sink != node.index {
                    println!("{} -> {sink}", app.names.first().map_or("?", |n| n));
                    drop(ctx.introspect().move_sink_input_by_name(app.index, &sink, None));
                }
                self.routed.insert(app.index);
            }
        }
        self.routed.retain(|i| snap.apps.iter().any(|a| a.index == *i));
    }

    fn meters(&mut self, ctx: &mut Context, streams: &mut HashMap<Tap, (Stream, u8, Instant)>, failed: &mut HashMap<Tap, Instant>) {
        streams.retain(|tap, (s, _, _)| {
            let keep = self.taps.contains(tap);
            if !keep {
                let _ = s.disconnect();
            }
            keep
        });
        failed.retain(|_, at| at.elapsed() < Duration::from_secs(3));
        for tap in &self.taps {
            if !streams.contains_key(tap) && !failed.contains_key(tap) {
                match self.record(ctx, tap) {
                    Some((s, ch)) => drop(streams.insert(tap.clone(), (s, ch, Instant::now()))),
                    None => drop(failed.insert(tap.clone(), Instant::now())),
                }
            }
        }
        let mut dead = Vec::new();
        for (tap, (stream, channels, _)) in streams.iter_mut() {
            match stream.get_state() {
                StreamState::Ready => {}
                StreamState::Creating | StreamState::Unconnected => continue,
                _ => {
                    dead.push(tap.clone());
                    continue;
                }
            }
            let ch = *channels as usize;
            let (mut sum, mut frames) = (vec![0f32; ch], 0usize);
            loop {
                match stream.peek() {
                    Ok(PeekResult::Data(data)) => {
                        for frame in data.chunks_exact(4 * ch) {
                            for (s, raw) in sum.iter_mut().zip(frame.chunks_exact(4)) {
                                let v = f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
                                *s += v * v;
                            }
                            frames += 1;
                        }
                        let _ = stream.discard();
                    }
                    Ok(PeekResult::Hole(_)) => drop(stream.discard()),
                    _ => break,
                }
            }
            if frames > 0 {
                let level = sum.iter().map(|s| (2.0 * s / frames as f32).sqrt().min(1.0)).collect();
                self.shared.lock().unwrap().levels.insert(tap.clone(), (level, Instant::now()));
            }
        }
        for tap in dead {
            streams.remove(&tap);
            failed.insert(tap, Instant::now());
        }
    }

    fn record(&self, ctx: &mut Context, tap: &Tap) -> Option<(Stream, u8)> {
        let s = self.shared.lock().unwrap();
        let raw = |list: &[Node], start: &str| list.iter().find(|n| n.name.starts_with(&format!("{start}.{NODE}"))).map(|n| n.name.clone());
        let (device, channels) = match tap {
            Tap::HardwareOut => (raw(&s.snap.sinks, "alsa_output")? + ".monitor", 10),
            Tap::HardwareIn => (raw(&s.snap.sources, "alsa_input")?, 10),
            Tap::Sink(n) => (s.snap.sinks.iter().find(|k| k.name == *n)?.name.clone() + ".monitor", 2),
            Tap::Source(n) => (s.snap.sources.iter().find(|k| k.name == *n)?.name.clone(), 2),
            Tap::App(_, sink) => (s.snap.sinks.iter().find(|k| k.index == *sink)?.name.clone() + ".monitor", 2),
        };
        drop(s);
        let spec = Spec { format: Format::FLOAT32NE, channels, rate: RATE };
        let mut map = pulse::channelmap::Map::default();
        if channels == 10 {
            map.set_len(10);
            for (i, p) in map.get_mut().iter_mut().enumerate() {
                *p = AUX[i];
            }
        } else {
            map.init_stereo();
        }
        let mut stream = Stream::new(ctx, "Pegel", &spec, Some(&map))?;
        if let Tap::App(index, _) = tap {
            stream.set_monitor_stream(*index).ok()?;
        }
        let bytes = RATE * 30 / 1000 * 4 * channels as u32;
        let attr = BufferAttr { maxlength: bytes * 8, tlength: u32::MAX, prebuf: u32::MAX, minreq: u32::MAX, fragsize: bytes };
        let flags = StreamFlags::DONT_MOVE | StreamFlags::ADJUST_LATENCY | StreamFlags::DONT_INHIBIT_AUTO_SUSPEND;
        stream.connect_record(Some(&device), Some(&attr), flags).ok()?;
        Some((stream, channels))
    }
}

use pulse::channelmap::Position as P;
const AUX: [P; 10] = [P::Aux0, P::Aux1, P::Aux2, P::Aux3, P::Aux4, P::Aux5, P::Aux6, P::Aux7, P::Aux8, P::Aux9];

/// Alle Listen anfordern. `open` zaehlt die noch ausstehenden Antworten.
fn ask(ctx: &Context, reply: &Rc<RefCell<Snapshot>>, open: &Rc<Cell<u32>>) {
    let intro = ctx.introspect();
    reply.take();
    open.set(4);
    let done = |open: &Rc<Cell<u32>>| {
        let open = open.clone();
        move || open.set(open.get().saturating_sub(1))
    };
    let text = |v: &Option<std::borrow::Cow<str>>| v.as_deref().unwrap_or("").to_string();

    let (r, end) = (reply.clone(), done(open));
    intro.get_server_info(move |i| {
        let mut s = r.borrow_mut();
        s.default_sink = text(&i.default_sink_name);
        s.default_source = text(&i.default_source_name);
        end();
    });
    let (r, end) = (reply.clone(), done(open));
    intro.get_sink_info_list(move |l| match l {
        ListResult::Item(i) => r.borrow_mut().sinks.push(Node {
            index: i.index, name: text(&i.name), title: text(&i.description), volume: volume_of(&i.volume), muted: i.mute, channels: i.volume.len(),
        }),
        _ => end(),
    });
    let (r, end) = (reply.clone(), done(open));
    intro.get_source_info_list(move |l| match l {
        ListResult::Item(i) if i.monitor_of_sink.is_none() => r.borrow_mut().sources.push(Node {
            index: i.index, name: text(&i.name), title: text(&i.description), volume: volume_of(&i.volume), muted: i.mute, channels: i.volume.len(),
        }),
        ListResult::Item(_) => {}
        _ => end(),
    });
    let (r, end) = (reply.clone(), done(open));
    intro.get_sink_input_info_list(move |l| match l {
        ListResult::Item(i) => {
            let mut names: Vec<String> = Vec::new();
            for key in ["application.name", "application.process.binary", "application.id", "node.name"] {
                if let Some(v) = i.proplist.get_str(key).filter(|v| !v.is_empty() && !names.contains(v)) {
                    names.push(v);
                }
            }
            if names.is_empty() {
                names.push(text(&i.name));
            }
            // Eigene Verbindungen zwischen Kanaelen und Geraet sind keine Programme
            if !names.iter().any(|n| n.starts_with("hercules.")) {
                let icon = ["application.icon_name", "application.id", "application.process.binary"].iter().filter_map(|k| i.proplist.get_str(k)).find(|n| has_icon(n));
                r.borrow_mut().apps.push(App {
                    index: i.index, names, icon: icon.unwrap_or_default(), sink: i.sink, volume: volume_of(&i.volume), muted: i.mute, channels: i.volume.len(),
                });
            }
        }
        _ => end(),
    });
}

/// Nicht bei jeder Aenderung auf der Platte suchen
fn has_icon(name: &str) -> bool {
    static SEEN: Mutex<BTreeMap<String, (bool, Option<Instant>)>> = Mutex::new(BTreeMap::new());
    let mut seen = SEEN.lock().unwrap();
    // Was fehlt, kann inzwischen installiert sein
    if let Some((found, _)) = seen.get(name).filter(|(found, at)| *found || at.is_some_and(|t| t.elapsed() < Duration::from_secs(30))) {
        return *found;
    }
    let found = crate::paint::find_icon(name).is_some();
    seen.insert(name.into(), (found, Some(Instant::now())));
    found
}
