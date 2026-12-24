//! Haelt die Verbindung zum Dienst und den letzten bekannten Stand
use crate::audio::Snapshot;
use crate::ipc::{Command, Event, Live, socket};
use eframe::egui;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Inner {
    live: Live,
    audio: Snapshot,
    links: crate::links::Info,
    out: Option<UnixStream>,
}

#[derive(Clone, Default)]
pub struct Client(Arc<Mutex<Inner>>);

impl Client {
    pub fn start(ctx: egui::Context) -> Self {
        let me = Self::default();
        let inner = me.0.clone();
        std::thread::spawn(move || {
            loop {
                if let Ok(stream) = socket().and_then(UnixStream::connect) {
                    inner.lock().unwrap().out = stream.try_clone().ok();
                    for line in BufReader::new(stream).lines().map_while(Result::ok) {
                        match serde_json::from_str(&line) {
                            Ok(Event::Live(l)) => inner.lock().unwrap().live = l,
                            Ok(Event::Links(l)) => inner.lock().unwrap().links = l,
                            Ok(Event::Audio(a)) => inner.lock().unwrap().audio = a,
                            Err(e) => eprintln!("Nachricht nicht verstanden: {e}"),
                        }
                        // Gezeichnet wird nur, wenn sich etwas geaendert hat
                        ctx.request_repaint();
                    }
                    *inner.lock().unwrap() = Inner::default();
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        me
    }

    pub fn send(&self, command: Command) {
        let mut inner = self.0.lock().unwrap();
        if let (Some(out), Ok(mut line)) = (&mut inner.out, serde_json::to_vec(&command)) {
            line.push(b'\n');
            let _ = out.write_all(&line);
        }
    }

    pub fn online(&self) -> bool {
        self.0.lock().unwrap().out.is_some()
    }

    pub fn state(&self) -> (Live, Snapshot, crate::links::Info) {
        let inner = self.0.lock().unwrap();
        (inner.live.clone(), inner.audio.clone(), inner.links.clone())
    }
}
