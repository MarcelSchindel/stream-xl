//! Discord ueber den lokalen Socket der Desktop-App.
//! Dafuer braucht jeder eine eigene, kostenlose Discord-App, weil Discord die Sprachsteuerung
//! nur dem Besitzer, eingetragenen Testern und geprueften Apps erlaubt.
use super::net::{http, wait};
use super::{Closed, Desk, Discord, Job, Pending, Phase, Token, Value, inner};
use serde_json::{Value as Json, json};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// Muss genauso in der Discord-App eingetragen sein
pub const REDIRECT: &str = "http://localhost";

struct Pipe {
    sock: UnixStream,
    buf: Vec<u8>,
    nr: u64,
}

fn sockets() -> Vec<PathBuf> {
    let Some(base) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) else { return vec![] };
    let dirs = ["", "app/com.discordapp.Discord", "app/com.discordapp.DiscordCanary", "snap.discord", ".flatpak/com.discordapp.Discord/xdg-run"];
    dirs.iter().flat_map(|d| (0..10).map(move |i| (d, i))).map(|(d, i)| base.join(d).join(format!("discord-ipc-{i}"))).filter(|p| p.exists()).collect()
}

impl Pipe {
    fn open(client: &str) -> io::Result<Self> {
        let sock = sockets().iter().find_map(|p| UnixStream::connect(p).ok()).ok_or_else(|| io::Error::other("Discord läuft nicht"))?;
        sock.set_write_timeout(Some(Duration::from_secs(3)))?;
        let mut me = Self { sock, buf: vec![], nr: 0 };
        me.frame(0, &json!({ "v": 1, "client_id": client }))?;
        Ok(me)
    }

    fn frame(&mut self, op: u32, data: &Json) -> io::Result<()> {
        let text = data.to_string();
        let mut out = Vec::with_capacity(8 + text.len());
        out.extend(op.to_le_bytes());
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(text.as_bytes());
        self.sock.write_all(&out)
    }

    fn command(&mut self, cmd: &str, args: Json, evt: Option<&str>) -> io::Result<()> {
        self.nr += 1;
        let mut m = json!({ "cmd": cmd, "args": args, "nonce": self.nr.to_string() });
        if let Some(e) = evt {
            m["evt"] = e.into();
        }
        self.frame(1, &m)
    }

    fn next(&mut self) -> io::Result<Option<Json>> {
        loop {
            if self.buf.len() >= 8 {
                let word = |i: usize| u32::from_le_bytes(self.buf[i..i + 4].try_into().unwrap());
                let (op, len) = (word(0), word(4) as usize);
                if len > 16 << 20 {
                    return Err(io::Error::other("unverständliche Antwort"));
                }
                if self.buf.len() >= 8 + len {
                    let data: Json = serde_json::from_slice(&self.buf[8..8 + len]).unwrap_or(Json::Null);
                    self.buf.drain(..8 + len);
                    match op {
                        1 => return Ok(Some(data)),
                        2 => return Err(io::Error::other(data["message"].as_str().unwrap_or("Discord hat getrennt").to_string())),
                        3 => self.frame(4, &data)?,
                        _ => {}
                    }
                    continue;
                }
            }
            let mut part = [0; 8192];
            self.sock.set_nonblocking(true)?;
            let n = self.sock.read(&mut part);
            self.sock.set_nonblocking(false)?;
            match n {
                Ok(0) => return Err(io::Error::other("Discord wurde beendet")),
                Ok(n) => self.buf.extend(&part[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(e) => return Err(e),
            }
        }
    }
}

fn token_url() -> String {
    std::env::var("STREAM_XL_DISCORD_URL").unwrap_or_else(|_| "https://discord.com".into()) + "/api/oauth2/token"
}

fn exchange(access: &Discord, form: &[(&str, &str)]) -> io::Result<Token> {
    let id = access.client_id.trim();
    let mut all = vec![("client_id", id), ("client_secret", access.client_secret.trim())];
    all.extend(form);
    let (status, j) = http("POST", &token_url(), &[], Some(&all), None)?;
    match (j["access_token"].as_str(), j["refresh_token"].as_str()) {
        (Some(a), r) if status == 200 => {
            let t = Token { access: a.into(), refresh: r.unwrap_or("").into(), client: id.into() };
            Token::store("discord", Some(t.clone()));
            Ok(t)
        }
        _ => Err(io::Error::other(match j["error"].as_str() {
            Some("invalid_client") => "Client-ID oder Client-Secret stimmt nicht".into(),
            _ if j["error_description"].as_str().is_some_and(|d| d.contains("redirect_uri")) => format!("In der Discord-App fehlt die Weiterleitung {REDIRECT}"),
            other => format!("Anmeldung abgelehnt ({status} {})", other.unwrap_or("")),
        })),
    }
}

pub(super) fn run(mut desk: Desk, access: Discord) -> Result<(), Closed> {
    let mut used = Default::default();
    let mut login = false;
    loop {
        let e = match session(&mut desk, &access, &mut login)? {
            Ok(()) => io::Error::other("getrennt"),
            Err(e) => e,
        };
        desk.clear();
        desk.status(Phase::Waiting, e.to_string());
        login = desk.pause(Duration::from_secs(5), &mut used)?;
    }
}

fn session(desk: &mut Desk, access: &Discord, login: &mut bool) -> Result<io::Result<()>, Closed> {
    macro_rules! ok {
        ($e:expr) => { match $e { Ok(v) => v, Err(e) => return Ok(Err(e)) } };
    }
    let id = access.client_id.trim().to_string();
    let mut p = ok!(Pipe::open(&id));
    let mut token = Token::load("discord", &id);
    let mut fresh = false;
    let mut ready = false;
    let mut connected = false;
    let mut scopes = true;
    let mut pending = Pending::new(50);
    let mut settings = json!({});
    let ask = |p: &mut Pipe, full: bool| {
        let s: &[&str] = if full { &["identify", "rpc", "rpc.voice.read", "rpc.voice.write"] } else { &["identify", "rpc"] };
        p.command("AUTHORIZE", json!({ "client_id": id, "scopes": s }), None)
    };
    loop {
        while let Some(m) = ok!(p.next()) {
            let failed = m["evt"] == "ERROR";
            let data = &m["data"];
            match (m["cmd"].as_str().unwrap_or(""), m["evt"].as_str().unwrap_or("")) {
                ("DISPATCH", "READY") => {
                    connected = true;
                    if *login {
                        desk.status(Phase::Login, "Bestätige die Anfrage jetzt in Discord");
                        ok!(ask(&mut p, scopes));
                    } else if let Some(t) = &token {
                        ok!(p.command("AUTHENTICATE", json!({ "access_token": t.access }), None));
                    } else {
                        desk.status(Phase::Login, "Noch nicht angemeldet");
                    }
                    *login = false;
                }
                ("AUTHORIZE", _) if failed && scopes && data["message"].as_str().is_some_and(|t| t.to_lowercase().contains("scope")) => {
                    scopes = false;
                    ok!(ask(&mut p, scopes));
                }
                ("AUTHORIZE", _) if failed => desk.status(Phase::Login, format!("Discord lehnt ab: {}", data["message"].as_str().unwrap_or("ohne Grund"))),
                ("AUTHORIZE", _) => {
                    let code = data["code"].as_str().unwrap_or("").to_string();
                    match exchange(access, &[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", REDIRECT)]) {
                        Ok(t) => {
                            ok!(p.command("AUTHENTICATE", json!({ "access_token": t.access }), None));
                            (token, fresh) = (Some(t), true);
                        }
                        Err(e) => desk.status(Phase::Login, e.to_string()),
                    }
                }
                ("AUTHENTICATE", _) if failed => {
                    // Abgelaufen: einmal erneuern
                    let old = token.take().filter(|t| !fresh && !t.refresh.is_empty());
                    fresh = true;
                    match old.map(|t| exchange(access, &[("grant_type", "refresh_token"), ("refresh_token", &t.refresh)])) {
                        Some(Ok(t)) => {
                            ok!(p.command("AUTHENTICATE", json!({ "access_token": t.access }), None));
                            token = Some(t);
                        }
                        Some(Err(e)) if e.kind() != io::ErrorKind::Other => return Ok(Err(e)),
                        _ => desk.status(Phase::Login, "Die Anmeldung ist abgelaufen"),
                    }
                }
                ("AUTHENTICATE", _) => {
                    ready = true;
                    desk.status(Phase::Ready, format!("Angemeldet als {}", data["user"]["global_name"].as_str().or(data["user"]["username"].as_str()).unwrap_or("?")));
                    ok!(p.command("GET_VOICE_SETTINGS", json!({}), None));
                    ok!(p.command("GET_SELECTED_VOICE_CHANNEL", json!({}), None));
                    ok!(p.command("SUBSCRIBE", json!({}), Some("VOICE_SETTINGS_UPDATE")));
                    ok!(p.command("SUBSCRIBE", json!({}), Some("VOICE_CHANNEL_SELECT")));
                }
                (cmd, _) if failed => eprintln!("Discord, {cmd}: {}", data["message"].as_str().unwrap_or("abgelehnt")),
                ("GET_VOICE_SETTINGS" | "SET_VOICE_SETTINGS", _) | ("DISPATCH", "VOICE_SETTINGS_UPDATE") => {
                    merge(&mut settings, data);
                    show(desk, &settings);
                }
                ("GET_SELECTED_VOICE_CHANNEL", _) => channel(desk, data["id"].is_string()),
                ("DISPATCH", "VOICE_CHANNEL_SELECT") => channel(desk, data["channel_id"].is_string()),
                _ => {}
            }
        }
        while let Some(job) = desk.next()? {
            match job {
                Job::Login if connected => {
                    desk.status(Phase::Login, "Bestätige die Anfrage jetzt in Discord");
                    fresh = false;
                    ok!(ask(&mut p, scopes));
                }
                Job::Trigger(k) if ready => {
                    let now = desk.value(inner(&k)).is_some_and(|v| v.active);
                    ok!(act(&mut p, inner(&k), !now));
                }
                Job::Off(k, off) if ready => ok!(act(&mut p, inner(&k), off)),
                Job::Volume(k, v) if ready => drop(pending.values.insert(k, v)),
                _ => {}
            }
        }
        for (k, v) in pending.take() {
            let args = match inner(&k) {
                "mic" => json!({ "input": { "volume": v as f64 / 100.0 } }),
                // Discord erlaubt bis 200 %, der Regler geht bewusst nur bis 100 %
                "output" => json!({ "output": { "volume": v as f64 / 100.0 } }),
                _ => continue,
            };
            ok!(p.command("SET_VOICE_SETTINGS", args, None));
        }
        wait(&[&p.sock, &desk.woken], pending.wait(Duration::from_secs(60)));
    }
}

/// Discord schickt manchmal nur die geaenderten Felder
fn merge(all: &mut Json, new: &Json) {
    match (all.as_object_mut(), new.as_object()) {
        (Some(a), Some(n)) => n.iter().for_each(|(k, v)| merge(a.entry(k).or_insert(Json::Null), v)),
        _ => *all = new.clone(),
    }
}

fn show(desk: &Desk, s: &Json) {
    let (mute, deaf) = (s["mute"] == true, s["deaf"] == true);
    let volume = |k: &str| (s[k]["volume"].as_f64().unwrap_or(0.0) * 100.0).round().clamp(0.0, 10000.0) as i32;
    desk.put("mic", Value { volume: volume("input"), off: mute || deaf, active: mute || deaf });
    desk.put("output", Value { volume: volume("output"), off: deaf, active: deaf });
}

fn channel(desk: &Desk, inside: bool) {
    desk.put("leave", Value { volume: 0, off: !inside, active: inside });
}

fn act(p: &mut Pipe, what: &str, on: bool) -> io::Result<()> {
    match what.split_once(':').unwrap_or((what, "")) {
        // Wer taub ist und das Mikro einschaltet, will auch wieder hoeren
        ("mic", _) => p.command("SET_VOICE_SETTINGS", if on { json!({ "mute": true }) } else { json!({ "mute": false, "deaf": false }) }, None),
        ("output", _) => p.command("SET_VOICE_SETTINGS", json!({ "deaf": on }), None),
        ("leave", _) => p.command("SELECT_VOICE_CHANNEL", json!({ "channel_id": null, "force": true }), None),
        ("join", id) => p.command("SELECT_VOICE_CHANNEL", json!({ "channel_id": id.trim(), "force": true }), None),
        _ => Ok(()),
    }
}
