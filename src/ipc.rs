//! Verbindung zwischen Dienst und Oberflaeche: eine JSON-Zeile je Nachricht
//! ueber einen Socket, den nur der eigene Benutzer erreicht.
use crate::audio::Snapshot;
use crate::config::{Actions, Target};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

/// Was sich laufend aendert
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Live {
    /// Version des Dienstes, nach einem Update kann noch die alte laufen
    #[serde(default)]
    pub version: String,
    pub connected: bool,
    pub virtual_mode: bool,
    pub page: usize,
    pub buttons: u32,
    /// Am Geraet gewaehlter Mix: 0 Creator, 1 Audience
    pub mix: usize,
    /// Creator-Mix, Lautstaerke 0 bis 10000 und stumm je Hardware-Kanal
    pub channels: [(i32, bool); 8],
    pub audience: [(i32, bool); 8],
    pub headphone: i32,
    pub knobs: [Option<(i32, bool)>; 4],
    pub keys: [bool; 4],
    /// 0 bis 255
    pub levels: [[u8; 2]; 4],
    /// Dasselbe fuer den Mix, der gerade nicht aktiv ist. Nur fuer Geraetekanaele.
    pub other_levels: [[u8; 2]; 4],
    pub mute_all: bool,
    pub config_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Live(Live),
    Audio(Snapshot),
    Links(crate::links::Info),
    Debug(crate::debug::Report),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    Volume(Target, i32),
    Mute(Target, bool),
    /// Geraetekanal, Mix, Lautstaerke
    MixVolume(usize, usize, i32),
    Page(usize),
    MuteAll,
    Do(Actions),
    MoveApp(u32, String),
    DefaultSink(String),
    DefaultSource(String),
    Reload,
    /// Zugangsdaten neu lesen
    Access,
    Login(String),
    /// Haelt die Mitschrift fuer den Entwicklermodus drei Sekunden am Laufen
    Debug,
    /// Display neu aufbauen
    Redraw,
}

pub fn socket() -> io::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR fehlt, bitte in einer normalen Sitzung starten"))?;
    Ok(PathBuf::from(dir).join("stream-xl.sock"))
}

pub struct Server {
    new: mpsc::Receiver<UnixStream>,
    pub commands: mpsc::Receiver<Command>,
    clients: Vec<UnixStream>,
}

impl Server {
    pub fn start() -> io::Result<Self> {
        let path = socket()?;
        if UnixStream::connect(&path).is_ok() {
            return Err(io::Error::other("Der Dienst laeuft schon"));
        }
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        let (tx_new, new) = mpsc::channel();
        let (tx, commands) = mpsc::channel();
        std::thread::Builder::new().name("socket".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let Ok(reader) = stream.try_clone() else { continue };
                let _ = stream.set_write_timeout(Some(Duration::from_millis(50)));
                let tx = tx.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(reader).lines().map_while(Result::ok) {
                        match serde_json::from_str(&line) {
                            Ok(c) => drop(tx.send(c)),
                            Err(e) => eprintln!("Befehl nicht verstanden: {e}"),
                        }
                    }
                });
                let _ = tx_new.send(stream);
            }
        })?;
        Ok(Self { new, commands, clients: Vec::new() })
    }

    pub fn has_clients(&self) -> bool {
        !self.clients.is_empty()
    }

    /// Neue Verbindungen annehmen. true, wenn jemand dazukam.
    pub fn accept(&mut self) -> bool {
        let before = self.clients.len();
        self.clients.extend(self.new.try_iter());
        self.clients.len() > before
    }

    pub fn send(&mut self, event: &Event) {
        let Ok(mut line) = serde_json::to_vec(event) else { return };
        line.push(b'\n');
        self.clients.retain_mut(|c| c.write_all(&line).is_ok());
    }
}
