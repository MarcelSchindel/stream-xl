//! Kleine Helfer fuer Netz und Sockets
use serde_json::Value as Json;
use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::os::fd::{AsRawFd, RawFd};
use std::time::Duration;
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

/// Schlafen, bis irgendwo etwas ankommt oder die Zeit um ist
pub fn wait(sources: &[&dyn AsRawFd], time: Duration) {
    let mut fds: Vec<libc::pollfd> = sources.iter().map(|s| libc::pollfd { fd: s.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
    // SAFETY: fds ist ein gueltiges, beschreibbares Feld dieser Laenge
    unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, time.as_millis().clamp(1, i32::MAX as u128) as i32) };
}

pub struct Ws(WebSocket<MaybeTlsStream<TcpStream>>, RawFd);

impl AsRawFd for Ws {
    fn as_raw_fd(&self) -> RawFd {
        self.1
    }
}

impl Ws {
    pub fn connect(url: &str) -> io::Result<Self> {
        let uri: tungstenite::http::Uri = url.parse().map_err(|_| io::Error::other("Adresse ist ungültig"))?;
        let host = uri.host().ok_or_else(|| io::Error::other("Adresse ist ungültig"))?;
        let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("wss") { 443 } else { 80 });
        let mut last = io::Error::other("Name nicht gefunden");
        let mut tcp = None;
        for addr in (host.trim_matches(['[', ']']), port).to_socket_addrs()? {
            match TcpStream::connect_timeout(&addr, Duration::from_secs(4)) {
                Ok(s) => { tcp = Some(s); break }
                Err(e) => last = e,
            }
        }
        let tcp = tcp.ok_or(last)?;
        let fd = tcp.as_raw_fd();
        tcp.set_nodelay(true)?;
        tcp.set_read_timeout(Some(Duration::from_secs(8)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(8)))?;
        let control = tcp.try_clone()?;
        let (ws, _) = tungstenite::client_tls(url, tcp).map_err(|e| io::Error::other(e.to_string()))?;
        control.set_nonblocking(true)?;
        Ok(Self(ws, fd))
    }

    pub fn send(&mut self, value: &Json) -> io::Result<()> {
        self.done(|ws| ws.send(Message::text(value.to_string())))
    }

    fn done(&mut self, f: impl FnOnce(&mut WebSocket<MaybeTlsStream<TcpStream>>) -> tungstenite::Result<()>) -> io::Result<()> {
        match f(&mut self.0) {
            // Der Rest geht beim naechsten Aufruf raus
            Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            other => other.map_err(|e| io::Error::other(e.to_string())),
        }
    }

    /// Naechste Textnachricht oder None, wenn gerade nichts da ist
    pub fn text(&mut self) -> io::Result<Option<String>> {
        loop {
            match self.0.read() {
                Ok(Message::Text(t)) => return Ok(Some(t.to_string())),
                Ok(Message::Close(c)) => return Err(io::Error::other(c.map_or("Gegenseite hat getrennt".into(), |c| format!("{} ({})", c.reason, u16::from(c.code))))),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                    self.done(|ws| ws.flush())?;
                    return Ok(None);
                }
                Err(e) => return Err(io::Error::other(e.to_string())),
            }
        }
    }

    pub fn json(&mut self) -> io::Result<Option<Json>> {
        self.text()?.map(|t| serde_json::from_str(&t).map_err(io::Error::other)).transpose()
    }
}

/// HTTP-Anfrage mit JSON-Antwort. Fehlercodes sind hier keine Fehler.
pub fn http(method: &str, url: &str, headers: &[(&str, &str)], form: Option<&[(&str, &str)]>, json: Option<&Json>) -> io::Result<(u16, Json)> {
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(15))).build().into();
    let fail = |e: ureq::Error| io::Error::other(e.to_string());
    let mut answer = if method == "GET" {
        headers.iter().fold(agent.get(url), |r, (k, v)| r.header(*k, *v)).call().map_err(fail)?
    } else {
        let r = headers.iter().fold(agent.post(url), |r, (k, v)| r.header(*k, *v));
        match (form, json) {
            (Some(f), _) => r.send_form(f.iter().copied()).map_err(fail)?,
            (_, Some(j)) => r.send_json(j).map_err(fail)?,
            _ => r.send_empty().map_err(fail)?,
        }
    };
    let status = answer.status().as_u16();
    let text = answer.body_mut().read_to_string().map_err(fail)?;
    Ok((status, serde_json::from_str(&text).unwrap_or(Json::Null)))
}

/// Verbindungsfehler verstaendlich ausdruecken
pub fn explain(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::ConnectionRefused => "nicht erreichbar, läuft das Programm?".into(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "antwortet nicht".into(),
        _ if ["HTTP error", "WebSocket protocol error"].iter().any(|t| e.to_string().starts_with(t)) => "unter dieser Adresse antwortet etwas anderes, bitte Adresse und Port prüfen".into(),
        _ => e.to_string(),
    }
}

/// Datei laden, Fortschritt in Prozent melden, SHA-256 zurueckgeben
pub fn download(url: &str, path: &std::path::Path, progress: &dyn Fn(u8)) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    const MOST: u64 = 200 << 20;
    let config = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(15))).timeout_global(Some(Duration::from_secs(900)));
    let agent: ureq::Agent = config.build().into();
    let mut answer = agent.get(url).header("User-Agent", "stream-xl").call().map_err(|e| io::Error::other(format!("Laden fehlgeschlagen: {e}")))?;
    let size = answer.body().content_length().unwrap_or(0);
    let mut body = answer.body_mut().as_reader().take(MOST);
    let mut file = std::fs::File::create(path)?;
    let (mut hash, mut buf, mut done, mut told) = (Sha256::new(), vec![0; 1 << 16], 0u64, 0u8);
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        hash.update(&buf[..n]);
        done += n as u64;
        let part = (done * 100).checked_div(size).unwrap_or(0).min(100) as u8;
        if part != told {
            told = part;
            progress(part);
        }
    }
    file.sync_all()?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
