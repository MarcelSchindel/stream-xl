//! Twitch: Clip, Marker und Chatnachricht. Anmeldung mit Code im Browser, ohne Geheimnis.
use super::net::http;
use super::{Closed, Desk, Job, Phase, Status, Token, Twitch, Value, inner, notify};
use serde_json::{Value as Json, json};
use std::io;
use std::time::{Duration, Instant};

const SCOPES: &str = "clips:edit channel:manage:broadcast user:write:chat";

fn base(name: &str, real: &str) -> String {
    std::env::var("STREAM_XL_TWITCH_URL").map(|u| format!("{u}/{name}")).unwrap_or_else(|_| real.into())
}

struct Session<'a> {
    client: &'a str,
    token: Token,
    user: String,
}

enum Fail {
    Login(String),
    Net(io::Error),
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Self {
        Self::Net(e)
    }
}

impl Session<'_> {
    fn renew(&mut self) -> Result<(), Fail> {
        let form = [("client_id", self.client), ("grant_type", "refresh_token"), ("refresh_token", &self.token.refresh)];
        let (status, j) = http("POST", &(base("id", "https://id.twitch.tv") + "/oauth2/token"), &[], Some(&form), None)?;
        if status >= 500 {
            return Err(io::Error::other(format!("Twitch antwortet mit {status}")).into());
        }
        self.token = keep(self.client, &j).ok_or_else(|| Fail::Login("Die Anmeldung ist abgelaufen".into()))?;
        Ok(())
    }

    fn call(&mut self, method: &str, path: &str, body: Option<&Json>) -> Result<(u16, Json), Fail> {
        for last in [false, true] {
            let bearer = format!("Bearer {}", self.token.access);
            let url = base("helix", "https://api.twitch.tv/helix") + path;
            let (status, j) = http(method, &url, &[("Client-Id", self.client), ("Authorization", &bearer)], None, body)?;
            if status != 401 || last {
                return Ok((status, j));
            }
            self.renew()?;
        }
        unreachable!()
    }

    fn who(&mut self) -> Result<String, Fail> {
        let (status, j) = self.call("GET", "/users", None)?;
        let user = &j["data"][0];
        match user["id"].as_str() {
            Some(id) if status == 200 => {
                self.user = id.into();
                Ok(user["display_name"].as_str().unwrap_or("?").into())
            }
            _ if status == 401 => Err(Fail::Login("Bitte neu anmelden".into())),
            _ => Err(io::Error::other(format!("Twitch antwortet mit {status}")).into()),
        }
    }
}

fn keep(client: &str, j: &Json) -> Option<Token> {
    let t = Token { access: j["access_token"].as_str()?.into(), refresh: j["refresh_token"].as_str().unwrap_or("").into(), client: client.into() };
    Token::store("twitch", Some(t.clone()));
    Some(t)
}

pub(super) fn run(mut desk: Desk, access: Twitch) -> Result<(), Closed> {
    let client = access.client_id.trim();
    let mut used = Default::default();
    loop {
        let Some(token) = Token::load("twitch", client) else {
            if desk.shared.lock().unwrap().info.status.get("twitch").is_none_or(|s| s.phase != Phase::Login) {
                desk.status(Phase::Login, "Noch nicht angemeldet");
            }
            if desk.pause(Duration::from_secs(3600), &mut used)? {
                login(&mut desk, client)?;
            }
            continue;
        };
        let mut s = Session { client, token, user: String::new() };
        match serve(&mut desk, &mut s)? {
            Fail::Login(text) => {
                Token::store("twitch", None);
                desk.status(Phase::Login, text);
            }
            Fail::Net(e) => {
                desk.status(Phase::Waiting, format!("Twitch: {e}"));
                if desk.pause(Duration::from_secs(20), &mut used)? {
                    login(&mut desk, client)?;
                }
            }
        }
        desk.clear();
    }
}

fn login(desk: &mut Desk, client: &str) -> Result<(), Closed> {
    let id = base("id", "https://id.twitch.tv");
    let start = http("POST", &format!("{id}/oauth2/device"), &[], Some(&[("client_id", client), ("scopes", SCOPES)]), None);
    let j = match start {
        Ok((200, j)) => j,
        Ok((status, j)) => {
            desk.status(Phase::Login, format!("Twitch lehnt ab: {} ({status})", j["message"].as_str().unwrap_or("Client-ID prüfen")));
            return Ok(());
        }
        Err(e) => {
            desk.status(Phase::Login, format!("Twitch: {e}"));
            return Ok(());
        }
    };
    let text = |k: &str| j[k].as_str().unwrap_or("").to_string();
    let device = text("device_code");
    desk.report(Status { phase: Phase::Login, text: "Bestätige die Anmeldung im Browser".into(), code: Some((text("verification_uri"), text("user_code"))) });
    let end = Instant::now() + Duration::from_secs(j["expires_in"].as_u64().unwrap_or(1800));
    let step = Duration::from_secs(j["interval"].as_u64().unwrap_or(5).max(1));
    let form = [("client_id", client), ("scopes", SCOPES), ("device_code", device.as_str()), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")];
    while Instant::now() < end {
        desk.pause(step, &mut Default::default())?;
        match http("POST", &format!("{id}/oauth2/token"), &[], Some(&form), None) {
            Ok((200, j)) if keep(client, &j).is_some() => return Ok(()),
            Ok((_, j)) if j["message"].as_str().is_some_and(|m| m.contains("pending") || m.contains("slow")) => {}
            Ok((_, j)) => {
                desk.status(Phase::Login, format!("Anmeldung abgebrochen: {}", j["message"].as_str().unwrap_or("ohne Grund")));
                return Ok(());
            }
            // Kurze Netzstoerung, weiter versuchen
            Err(_) => {}
        }
    }
    desk.status(Phase::Login, "Der Code ist abgelaufen, bitte noch einmal");
    Ok(())
}

fn serve(desk: &mut Desk, s: &mut Session) -> Result<Fail, Closed> {
    macro_rules! ok {
        ($e:expr) => { match $e { Ok(v) => v, Err(e) => return Ok(e.into()) } };
    }
    desk.status(Phase::Waiting, "Verbinde …");
    let name = ok!(s.who());
    desk.status(Phase::Ready, format!("Angemeldet als {name}"));
    let mut look = Instant::now();
    loop {
        if look <= Instant::now() {
            look = Instant::now() + Duration::from_secs(60);
            let (_, j) = ok!(s.call("GET", &format!("/streams?user_id={}", s.user), None));
            let live = j["data"].as_array().is_some_and(|d| !d.is_empty());
            desk.put("live", Value { volume: 0, off: !live, active: live });
        }
        while let Some(job) = desk.next()? {
            match job {
                Job::Trigger(k) => ok!(act(s, inner(&k))),
                Job::Login => login(desk, s.client).map(|()| ())?,
                _ => {}
            }
        }
        super::net::wait(&[&desk.woken], look.saturating_duration_since(Instant::now()));
    }
}

fn act(s: &mut Session, what: &str) -> Result<(), Fail> {
    let user = s.user.clone();
    let (kind, text) = what.split_once(':').unwrap_or((what, ""));
    let (status, j) = match kind {
        "clip" => s.call("POST", &format!("/clips?broadcaster_id={user}"), None)?,
        "marker" => s.call("POST", "/streams/markers", Some(&json!({ "user_id": user, "description": text })))?,
        "chat" if !text.trim().is_empty() => s.call("POST", "/chat/messages", Some(&json!({ "broadcaster_id": user, "sender_id": user, "message": text })))?,
        _ => return Ok(()),
    };
    let good = (200..300).contains(&status) && j["data"][0]["is_sent"] != false;
    match (kind, good) {
        ("clip", true) => notify(&format!("Clip erstellt: https://clips.twitch.tv/{}", j["data"][0]["id"].as_str().unwrap_or(""))),
        ("marker", true) => notify("Marker gesetzt"),
        (_, true) => {}
        (_, false) if status == 404 => notify("Das geht nur, während du live bist"),
        (_, false) => notify(&format!("Twitch: {}", j["message"].as_str().or(j["data"][0]["drop_reason"]["message"].as_str()).unwrap_or("hat nicht geklappt"))),
    }
    Ok(())
}
