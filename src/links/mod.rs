//! Verbindungen zu anderen Programmen: Discord, OBS, Home Assistant und Twitch.
//! Jede laeuft in einem eigenen Faden und nur, wenn sie eingerichtet ist.
//!
//! Alles wird ueber kurze Namen angesprochen:
//!   discord:mic discord:output discord:leave discord:join:KANAL
//!   obs:record obs:pause obs:stream obs:virtualcam obs:replay obs:save
//!   obs:scene:NAME obs:input:NAME obs:show:SZENE|QUELLE
//!   home:light.flur
//!   twitch:clip twitch:marker twitch:chat:TEXT twitch:live
mod discord;
mod home;
pub mod net;
mod obs;
mod twitch;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

pub const NAMES: [&str; 4] = ["discord", "obs", "home", "twitch"];

// ---------------------------------------------------------------- Zugangsdaten
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Discord {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Obs {
    pub address: String,
    pub password: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub url: String,
    pub token: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Twitch {
    pub client_id: String,
}

/// Von der App geschrieben, vom Dienst gelesen
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    pub discord: Discord,
    pub obs: Obs,
    pub home: Home,
    pub twitch: Twitch,
}

fn file(name: &str) -> PathBuf {
    crate::config::base_dir().join("hercules-stream").join(name)
}

/// Nur fuer den eigenen Benutzer lesbar, in einem Zug ersetzt
fn write_private(name: &str, text: &str) -> io::Result<()> {
    let path = file(name);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension("neu");
    let _ = std::fs::remove_file(&temp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
    f.write_all(text.as_bytes())?;
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    std::fs::rename(temp, path)
}

impl Access {
    pub fn load() -> Self {
        std::fs::read_to_string(file("zugang.toml")).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        write_private("zugang.toml", &format!("# Zugangsdaten von Stream XL. Nicht weitergeben.\n{text}"))
    }

    pub fn ready(&self, name: &str) -> bool {
        match name {
            "discord" => !self.discord.client_id.is_empty() && !self.discord.client_secret.is_empty(),
            "obs" => !self.obs.address.is_empty(),
            "home" => !self.home.url.is_empty() && !self.home.token.is_empty(),
            _ => !self.twitch.client_id.is_empty(),
        }
    }
}

/// Anmeldungen, die der Dienst selbst erneuert
#[derive(Clone, Default, Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: String,
    /// Eine Anmeldung gilt nur fuer die App, mit der sie entstand
    client: String,
}

static TOKENS: Mutex<()> = Mutex::new(());

fn tokens() -> BTreeMap<String, Token> {
    std::fs::read_to_string(file("anmeldung.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

impl Token {
    fn load(name: &str, client: &str) -> Option<Self> {
        tokens().remove(name).filter(|t| t.client == client && !t.access.is_empty())
    }

    fn store(name: &str, token: Option<Self>) {
        let _lock = TOKENS.lock().unwrap();
        let mut all = tokens();
        match token {
            Some(t) => drop(all.insert(name.into(), t)),
            None => drop(all.remove(name)),
        }
        if let Err(e) = write_private("anmeldung.json", &serde_json::to_string(&all).unwrap_or_default()) {
            eprintln!("Anmeldung nicht gespeichert: {e}");
        }
    }
}

// ---------------------------------------------------------------- Zustand
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Off,
    Waiting,
    /// Der Benutzer muss etwas tun
    Login,
    Ready,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub phase: Phase,
    pub text: String,
    /// Adresse und Code fuer eine Anmeldung im Browser
    pub code: Option<(String, String)>,
}

/// Was die App zur Auswahl braucht
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub status: BTreeMap<String, Status>,
    pub scenes: Vec<String>,
    pub inputs: Vec<String>,
    /// Szene und Quelle
    pub sources: Vec<(String, String)>,
    /// Kennung und Name
    pub entities: Vec<(String, String)>,
}

impl Info {
    pub fn on(&self, name: &str) -> bool {
        self.status.get(name).is_some_and(|s| s.phase != Phase::Off)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Value {
    /// 0 bis 10000
    pub volume: i32,
    /// Stumm oder ausgeschaltet
    pub off: bool,
    /// Zustand fuer Tasten: stumm, laeuft, ausgewaehlt, eingeschaltet
    pub active: bool,
}

#[derive(Default)]
struct Shared {
    info: Info,
    version: u64,
    values: HashMap<String, Value>,
    /// Selbst gesetzte Werte gelten kurz weiter, bis die Gegenseite nachzieht
    local: HashMap<String, (Value, Instant)>,
}

pub enum Job {
    /// Ausloesen oder umschalten
    Trigger(String),
    Volume(String, i32),
    Off(String, bool),
    /// Vom Benutzer angestossene Anmeldung
    Login,
    /// Diese Namen kommen in der Konfiguration vor
    Used(BTreeSet<String>),
}

/// Arbeitsplatz eines Fadens
struct Desk {
    name: &'static str,
    jobs: mpsc::Receiver<Job>,
    woken: UnixStream,
    shared: Arc<Mutex<Shared>>,
}

/// Der Faden soll enden, weil die Verbindung abgeschaltet oder neu eingerichtet wurde
struct Closed;

impl Desk {
    fn status(&self, phase: Phase, text: impl Into<String>) {
        self.report(Status { phase, text: text.into(), code: None });
    }

    fn report(&self, new: Status) {
        self.edit(|i| drop(i.status.insert(self.name.into(), new)));
    }

    fn edit(&self, change: impl FnOnce(&mut Info)) {
        let mut s = self.shared.lock().unwrap();
        let before = s.info.clone();
        change(&mut s.info);
        if s.info != before {
            s.version += 1;
        }
    }

    fn put(&self, key: &str, v: Value) {
        self.shared.lock().unwrap().values.insert(format!("{}:{key}", self.name), v);
    }

    fn value(&self, key: &str) -> Option<Value> {
        read(&self.shared.lock().unwrap(), &format!("{}:{key}", self.name))
    }

    /// Alles vergessen, zum Beispiel nach einem Verbindungsabbruch
    fn clear(&self) {
        let start = format!("{}:", self.name);
        let mut s = self.shared.lock().unwrap();
        s.values.retain(|k, _| !k.starts_with(&start));
        s.local.retain(|k, _| !k.starts_with(&start));
    }

    fn next(&mut self) -> Result<Option<Job>, Closed> {
        use std::io::Read;
        while self.woken.read(&mut [0; 64]).is_ok_and(|n| n > 0) {}
        match self.jobs.try_recv() {
            Ok(j) => Ok(Some(j)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(Closed),
        }
    }

    /// Pause zwischen Verbindungsversuchen. Some(true), wenn sich jemand anmelden will.
    fn pause(&mut self, time: Duration, used: &mut BTreeSet<String>) -> Result<bool, Closed> {
        let end = Instant::now() + time;
        loop {
            while let Some(job) = self.next()? {
                match job {
                    Job::Login => return Ok(true),
                    Job::Used(u) => *used = u,
                    _ => {}
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            net::wait(&[&self.woken], left);
        }
    }
}

fn read(s: &Shared, key: &str) -> Option<Value> {
    let real = s.values.get(key).copied();
    match s.local.get(key) {
        Some((v, until)) if *until > Instant::now() && real.is_some() => Some(*v),
        _ => real,
    }
}

/// Fasst schnelle Aenderungen beim Drehen zusammen
struct Pending {
    values: HashMap<String, i32>,
    gap: Duration,
    last: Instant,
}

impl Pending {
    fn new(ms: u64) -> Self {
        Self { values: HashMap::new(), gap: Duration::from_millis(ms), last: Instant::now() }
    }

    fn take(&mut self) -> Vec<(String, i32)> {
        if self.values.is_empty() || self.last.elapsed() < self.gap {
            return vec![];
        }
        self.last = Instant::now();
        self.values.drain().collect()
    }

    fn wait(&self, longest: Duration) -> Duration {
        if self.values.is_empty() { longest } else { self.gap.saturating_sub(self.last.elapsed()).max(Duration::from_millis(1)) }
    }
}

struct Worker {
    jobs: mpsc::Sender<Job>,
    wake: UnixStream,
}

impl Worker {
    fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
        let _ = (&self.wake).write(&[1]);
    }
}

pub struct Links {
    shared: Arc<Mutex<Shared>>,
    access: Access,
    used: BTreeSet<String>,
    workers: BTreeMap<&'static str, Worker>,
}

impl Links {
    pub fn start(used: BTreeSet<String>) -> Self {
        let mut me = Self { shared: Arc::default(), access: Access::default(), used, workers: BTreeMap::new() };
        me.reload();
        me
    }

    /// Zugangsdaten neu lesen und nur starten, was sich geaendert hat
    pub fn reload(&mut self) {
        let new = Access::load();
        let old = std::mem::replace(&mut self.access, new.clone());
        for name in NAMES {
            let same = match name {
                "discord" => old.discord == new.discord,
                "obs" => old.obs == new.obs,
                "home" => old.home == new.home,
                _ => old.twitch == new.twitch,
            };
            if same && self.workers.contains_key(name) == new.ready(name) {
                continue;
            }
            // Ohne Sender beendet sich der alte Faden
            self.workers.remove(name).inspect(|w| drop((&w.wake).write(&[1])));
            if new.ready(name) {
                match self.spawn(name) {
                    Ok(w) => drop(self.workers.insert(name, w)),
                    Err(e) => eprintln!("{name}: {e}"),
                }
            } else {
                let mut s = self.shared.lock().unwrap();
                s.info.status.remove(name);
                s.values.retain(|k, _| !k.starts_with(&format!("{name}:")));
                s.version += 1;
            }
        }
    }

    fn spawn(&self, name: &'static str) -> io::Result<Worker> {
        let (jobs, rx) = mpsc::channel();
        let (wake, woken) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;
        // Jeder Faden bekommt seinen eigenen Stand, damit ein alter dem neuen nichts ueberschreibt
        let desk = Desk { name, jobs: rx, woken, shared: self.shared.clone() };
        let (access, used) = (self.access.clone(), self.used.clone());
        std::thread::Builder::new().name(name.into()).spawn(move || {
            let _: Result<(), Closed> = match name {
                "discord" => discord::run(desk, access.discord),
                "obs" => obs::run(desk, access.obs),
                "home" => home::run(desk, access.home, used),
                _ => twitch::run(desk, access.twitch),
            };
        })?;
        Ok(Worker { jobs, wake })
    }

    pub fn set_used(&mut self, used: BTreeSet<String>) {
        if used != self.used {
            self.used = used;
            self.workers.values().for_each(|w| w.send(Job::Used(self.used.clone())));
        }
    }

    fn send(&self, key: &str, job: Job) {
        match key.split(':').next().and_then(|n| self.workers.get(n)) {
            Some(w) => w.send(job),
            None => eprintln!("{key}: Verbindung ist nicht eingerichtet"),
        }
    }

    pub fn login(&self, name: &str) {
        self.send(name, Job::Login);
    }

    pub fn trigger(&self, key: &str) {
        self.send(key, Job::Trigger(key.into()));
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        read(&self.shared.lock().unwrap(), key)
    }

    fn assume(&self, key: &str, change: impl FnOnce(&mut Value)) {
        let mut s = self.shared.lock().unwrap();
        if let Some(mut v) = read(&s, key) {
            change(&mut v);
            s.local.insert(key.into(), (v, Instant::now() + Duration::from_millis(1200)));
        }
    }

    pub fn set_volume(&self, key: &str, volume: i32) {
        self.assume(key, |v| {
            v.volume = volume;
            if key.starts_with("home:") {
                (v.off, v.active) = (volume == 0, volume > 0);
            }
        });
        self.send(key, Job::Volume(key.into(), volume));
    }

    pub fn set_off(&self, key: &str, off: bool) {
        self.assume(key, |v| {
            // Stumm heisst bei Ton "aktiv", bei Lampen "nicht aktiv"
            v.active = if key.starts_with("home:") || !(key.contains(":input:") || key.starts_with("discord:")) { !off } else { off };
            v.off = off;
        });
        self.send(key, Job::Off(key.into(), off));
    }

    pub fn info(&self, known: &mut u64) -> Option<Info> {
        let s = self.shared.lock().unwrap();
        (s.version != *known).then(|| {
            *known = s.version;
            s.info.clone()
        })
    }
}

/// Kurze Meldung auf dem Desktop
fn notify(text: &str) {
    let _ = std::process::Command::new("notify-send").args(["-a", "Stream XL", "Stream XL", text]).status();
}

/// Name ohne den Teil vor dem ersten Doppelpunkt
fn inner(key: &str) -> &str {
    key.split_once(':').map_or("", |k| k.1)
}
