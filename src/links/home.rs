//! Home Assistant ueber dessen WebSocket. Damit gehen auch Hue, Shelly und alles andere, was dort eingerichtet ist.
use super::net::{Ws, explain, wait};
use super::{Closed, Desk, Home, Job, Pending, Phase, Value, inner};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use std::io;
use std::time::{Duration, Instant};

/// Schloesser und Alarmanlagen fehlen absichtlich
const KINDS: [&str; 12] = ["light", "switch", "scene", "script", "input_boolean", "fan", "cover", "media_player", "automation", "button", "input_button", "humidifier"];

/// Aus dem Browser kopierte Adressen enthalten oft noch die Seite, gebraucht wird nur der Anfang
pub fn url(text: &str) -> String {
    let (scheme, rest) = text.trim().split_once("://").unwrap_or(("http", text.trim()));
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    format!("{}://{host}/api/websocket", if matches!(scheme, "https" | "wss") { "wss" } else { "ws" })
}

pub fn value(state: &Json) -> Value {
    let kind = state["entity_id"].as_str().unwrap_or("").split('.').next().unwrap_or("");
    let a = &state["attributes"];
    let s = state["state"].as_str().unwrap_or("");
    let on = match kind {
        "cover" => s != "closed",
        "media_player" => !matches!(s, "off" | "unavailable" | "unknown" | "standby"),
        _ => s == "on",
    };
    let part = match kind {
        "light" => a["brightness"].as_f64().map(|b| b / 255.0),
        "media_player" => a["volume_level"].as_f64(),
        "fan" => a["percentage"].as_f64().map(|p| p / 100.0),
        "cover" => a["current_position"].as_f64().map(|p| p / 100.0),
        "humidifier" => a["humidity"].as_f64().map(|p| p / 100.0),
        _ => None,
    };
    let volume = part.map_or(if on { 10000 } else { 0 }, |p| (p * 10000.0).round() as i32);
    Value { volume, off: !on, active: on }
}

pub(super) fn run(mut desk: Desk, access: Home, mut used: BTreeSet<String>) -> Result<(), Closed> {
    loop {
        desk.status(Phase::Waiting, "Verbinde …");
        let e = match session(&mut desk, &access, &mut used)? {
            Ok(()) => io::Error::other("getrennt"),
            Err(e) => e,
        };
        desk.clear();
        let login = e.to_string() == "auth";
        if login {
            desk.status(Phase::Login, "Home Assistant lehnt den Token ab");
        } else {
            desk.status(Phase::Waiting, format!("Home Assistant: {}", explain(&e)));
        }
        // Falsche Anmeldungen nicht wiederholen, Home Assistant sperrt sonst die Adresse
        desk.pause(Duration::from_secs(if login { 3600 } else { 8 }), &mut used)?;
    }
}

fn session(desk: &mut Desk, access: &Home, used: &mut BTreeSet<String>) -> Result<io::Result<()>, Closed> {
    macro_rules! ok {
        ($e:expr) => { match $e { Ok(v) => v, Err(e) => return Ok(Err(e)) } };
    }
    let mut ws = ok!(Ws::connect(&url(&access.url)));
    let mut nr = 0u64;
    let mut states = 0u64;
    // Von Home Assistant als Einstellung, Diagnose oder versteckt gekennzeichnet
    let mut minor: BTreeSet<String> = BTreeSet::new();
    let mut ready = false;
    let mut heard = Instant::now();
    let mut pinged = Instant::now();
    let mut pending = Pending::new(120);
    loop {
        while let Some(text) = ok!(ws.text()) {
            heard = Instant::now();
            // Fremde Aenderungen gar nicht erst zerlegen
            if ready && text.contains("\"state_changed\"") && !used.iter().any(|u| u.strip_prefix("home:").is_some_and(|id| text.contains(id))) {
                continue;
            }
            let m: Json = ok!(serde_json::from_str(&text).map_err(io::Error::other));
            match m["type"].as_str().unwrap_or("") {
                "auth_required" => ok!(ws.send(&json!({ "type": "auth", "access_token": access.token.trim() }))),
                "auth_invalid" => return Ok(Err(io::Error::other("auth"))),
                "auth_ok" => {
                    ready = true;
                    nr = 3;
                    states = 2;
                    ok!(ws.send(&json!({ "id": 1, "type": "config/entity_registry/list_for_display" })));
                    ok!(ws.send(&json!({ "id": 2, "type": "get_states" })));
                    ok!(ws.send(&json!({ "id": 3, "type": "subscribe_events", "event_type": "state_changed" })));
                }
                "result" if m["id"] == 1 => {
                    let list = m["result"]["entities"].as_array().into_iter().flatten();
                    minor = list.filter(|e| !e["ec"].is_null() || e["hb"] == true).filter_map(|e| e["ei"].as_str().map(Into::into)).collect();
                }
                "result" if m["id"].as_u64() == Some(states) => {
                    let mut list = Vec::new();
                    for s in m["result"].as_array().into_iter().flatten() {
                        let Some(id) = s["entity_id"].as_str().filter(|id| KINDS.contains(&id.split('.').next().unwrap_or(""))) else { continue };
                        desk.put(id, value(s));
                        if minor.contains(id) && !used.contains(&format!("home:{id}")) {
                            continue;
                        }
                        list.push((id.to_string(), s["attributes"]["friendly_name"].as_str().unwrap_or(id).to_string()));
                    }
                    list.sort_by_key(|e| e.1.to_lowercase());
                    desk.status(Phase::Ready, format!("Verbunden, {} Geräte und Szenen", list.len()));
                    desk.edit(|i| i.entities = list);
                }
                "result" if m["success"] == false => eprintln!("Home Assistant: {}", m["error"]["message"].as_str().unwrap_or("abgelehnt")),
                "event" => {
                    let new = &m["event"]["data"]["new_state"];
                    if let Some(id) = new["entity_id"].as_str() {
                        desk.put(id, value(new));
                    }
                }
                _ => {}
            }
        }
        let mut calls = Vec::new();
        while let Some(job) = desk.next()? {
            match job {
                Job::Used(u) => {
                    *used = u;
                    // Fuer neu benutzte Geraete den aktuellen Stand holen
                    if ready {
                        nr += 1;
                        states = nr;
                        ok!(ws.send(&json!({ "id": nr, "type": "get_states" })));
                    }
                }
                Job::Trigger(k) => calls.push(service(inner(&k), None)),
                Job::Off(k, off) => calls.push(service(inner(&k), Some(off))),
                Job::Volume(k, v) => drop(pending.values.insert(k, v)),
                Job::Login => {}
            }
        }
        calls.extend(pending.take().iter().filter_map(|(k, v)| level(inner(k), *v)));
        for (id, domain, action, data) in calls.into_iter().filter(|_| ready) {
            nr += 1;
            ok!(ws.send(&json!({ "id": nr, "type": "call_service", "domain": domain, "service": action, "service_data": data, "target": { "entity_id": id } })));
        }
        if heard.elapsed() > Duration::from_secs(75) {
            return Ok(Err(io::ErrorKind::TimedOut.into()));
        }
        if ready && heard.elapsed() > Duration::from_secs(30) && pinged.elapsed() > Duration::from_secs(20) {
            pinged = Instant::now();
            nr += 1;
            ok!(ws.send(&json!({ "id": nr, "type": "ping" })));
        }
        wait(&[&ws, &desk.woken], pending.wait(Duration::from_secs(31)));
    }
}

type Call = (String, String, &'static str, Json);

pub fn service(id: &str, off: Option<bool>) -> Call {
    let kind = id.split('.').next().unwrap_or("");
    let action = match (kind, off) {
        ("scene" | "script", _) => "turn_on",
        ("button" | "input_button", _) => "press",
        ("cover", None) => "toggle",
        ("cover", Some(true)) => "close_cover",
        ("cover", Some(false)) => "open_cover",
        (_, None) => "toggle",
        (_, Some(true)) => "turn_off",
        (_, Some(false)) => "turn_on",
    };
    (id.into(), kind.into(), action, json!({}))
}

pub fn level(id: &str, v: i32) -> Option<Call> {
    let kind = id.split('.').next().unwrap_or("");
    let percent = (v as f64 / 100.0).round() as i64;
    let (action, data) = match kind {
        "light" if percent == 0 => ("turn_off", json!({})),
        "light" => ("turn_on", json!({ "brightness_pct": percent })),
        "media_player" => ("volume_set", json!({ "volume_level": v as f64 / 10000.0 })),
        "fan" => ("set_percentage", json!({ "percentage": percent })),
        "cover" => ("set_cover_position", json!({ "position": percent })),
        "humidifier" => ("set_humidity", json!({ "humidity": percent })),
        _ => return None,
    };
    Some((id.into(), kind.into(), action, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_states() {
        assert_eq!(url("homeassistant.local:8123"), "ws://homeassistant.local:8123/api/websocket");
        assert_eq!(url("http://10.0.0.14/home/overview"), "ws://10.0.0.14/api/websocket");
        assert_eq!(url("https://ha.example.org/lovelace?edit=1#x"), "wss://ha.example.org/api/websocket");
        assert_eq!(url("https://ha.example.org/"), "wss://ha.example.org/api/websocket");
        let v = value(&json!({ "entity_id": "light.x", "state": "on", "attributes": { "brightness": 51 } }));
        assert_eq!(v, Value { volume: 2000, off: false, active: true });
        assert_eq!(value(&json!({ "entity_id": "light.x", "state": "off", "attributes": { "brightness": null } })), Value { volume: 0, off: true, active: false });
        assert_eq!(service("light.x", None).2, "toggle");
        assert_eq!(service("scene.abend", None).2, "turn_on");
        assert!(level("switch.x", 100).is_none());
    }
}
