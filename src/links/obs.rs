//! OBS Studio ueber obs-websocket 5 (in OBS ab Version 28 enthalten)
use super::net::{Ws, explain, wait};
use super::{Closed, Desk, Job, Obs, Pending, Phase, Value, inner};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io;
use std::time::{Duration, Instant};

pub fn auth(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |t: String| STANDARD.encode(Sha256::digest(t.as_bytes()));
    hash(hash(format!("{password}{salt}")) + challenge)
}

pub fn url(address: &str) -> String {
    let a = address.trim().trim_start_matches("ws://").trim_end_matches('/');
    let port = a.rsplit(':').next().is_some_and(|p| p.len() < a.len() && p.parse::<u16>().is_ok());
    if port { format!("ws://{a}") } else { format!("ws://{a}:4455") }
}

#[derive(Default)]
struct State {
    nr: u64,
    scene: String,
    scenes: Vec<String>,
    /// Szene und Quelle -> Nummer, sichtbar
    items: BTreeMap<(String, String), (i64, bool)>,
    inputs: BTreeMap<String, (f64, bool)>,
}

pub(super) fn run(mut desk: Desk, access: Obs) -> Result<(), Closed> {
    let mut used = Default::default();
    loop {
        desk.status(Phase::Waiting, "Verbinde …");
        let e = match session(&mut desk, &access)? {
            Ok(()) => io::Error::other("getrennt"),
            Err(e) => e,
        };
        desk.clear();
        desk.edit(|i| (i.scenes, i.inputs, i.sources) = Default::default());
        let text = e.to_string();
        let (phase, text) = if text.contains("4009") { (Phase::Login, "Das Passwort stimmt nicht".to_string()) } else { (Phase::Waiting, format!("OBS: {}", explain(&e))) };
        desk.status(phase, text);
        desk.pause(Duration::from_secs(if phase == Phase::Login { 60 } else { 5 }), &mut used)?;
    }
}

fn session(desk: &mut Desk, access: &Obs) -> Result<io::Result<()>, Closed> {
    macro_rules! ok {
        ($e:expr) => { match $e { Ok(v) => v, Err(e) => return Ok(Err(e)) } };
    }
    let mut ws = ok!(Ws::connect(&url(&access.address)));
    let mut st = State::default();
    let mut pending = Pending::new(40);
    let mut refresh: Option<Instant> = None;
    let mut ready = false;
    loop {
        while let Some(m) = ok!(ws.json()) {
            let d = &m["d"];
            match m["op"].as_i64() {
                Some(0) => {
                    let mut id = json!({ "rpcVersion": 1 });
                    if let (Some(c), Some(s)) = (d["authentication"]["challenge"].as_str(), d["authentication"]["salt"].as_str()) {
                        id["authentication"] = auth(&access.password, s, c).into();
                    }
                    ok!(ws.send(&json!({ "op": 1, "d": id })));
                }
                Some(2) => {
                    ready = true;
                    desk.status(Phase::Ready, "Verbunden");
                    ok!(ask_all(&mut ws, &mut st));
                }
                Some(5) => {
                    if event(desk, &mut st, d) {
                        refresh.get_or_insert(Instant::now() + Duration::from_millis(300));
                    }
                }
                Some(7) => ok!(answer(desk, &mut ws, &mut st, d)),
                _ => {}
            }
        }
        while let Some(job) = desk.next()? {
            if !ready {
                continue;
            }
            match job {
                Job::Trigger(k) => ok!(trigger(&mut ws, &mut st, inner(&k), None)),
                Job::Off(k, off) => ok!(trigger(&mut ws, &mut st, inner(&k), Some(off))),
                Job::Volume(k, v) => drop(pending.values.insert(k, v)),
                _ => {}
            }
        }
        for (k, v) in pending.take() {
            if let Some(name) = inner(&k).strip_prefix("input:") {
                let part = v as f64 / 10000.0;
                ok!(request(&mut ws, &mut st, "SetInputVolume", json!({ "inputName": name, "inputVolumeMul": part * part * part })));
            }
        }
        if refresh.is_some_and(|t| t <= Instant::now()) {
            refresh = None;
            ok!(ask_all(&mut ws, &mut st));
        }
        let longest = refresh.map_or(Duration::from_secs(30), |t| t.saturating_duration_since(Instant::now()));
        wait(&[&ws, &desk.woken], pending.wait(longest));
    }
}

/// Die Anfrage steht in der Kennung, damit die Antwort zugeordnet werden kann
fn request(ws: &mut Ws, st: &mut State, kind: &str, data: Json) -> io::Result<()> {
    st.nr += 1;
    let about = data["inputName"].as_str().or(data["sceneName"].as_str()).unwrap_or("").to_string();
    ws.send(&json!({ "op": 6, "d": { "requestType": kind, "requestId": format!("{}:{about}", st.nr), "requestData": data } }))
}

fn ask_all(ws: &mut Ws, st: &mut State) -> io::Result<()> {
    for kind in ["GetSceneList", "GetInputList", "GetRecordStatus", "GetStreamStatus", "GetVirtualCamStatus", "GetReplayBufferStatus"] {
        request(ws, st, kind, json!({}))?;
    }
    Ok(())
}

fn flag(desk: &Desk, key: &str, on: bool) {
    desk.put(key, Value { volume: 0, off: !on, active: on });
}

fn put_input(desk: &Desk, name: &str, (mul, muted): (f64, bool)) {
    desk.put(&format!("input:{name}"), Value { volume: (mul.max(0.0).cbrt() * 10000.0).round().min(10000.0) as i32, off: muted, active: muted });
}

fn put_scene(desk: &Desk, st: &State) {
    st.scenes.iter().for_each(|s| flag(desk, &format!("scene:{s}"), *s == st.scene));
}

/// true, wenn die Listen neu geholt werden muessen
fn event(desk: &Desk, st: &mut State, d: &Json) -> bool {
    let e = &d["eventData"];
    let name = |k: &str| e[k].as_str().unwrap_or("").to_string();
    match d["eventType"].as_str().unwrap_or("") {
        "CurrentProgramSceneChanged" => {
            st.scene = name("sceneName");
            put_scene(desk, st);
        }
        "InputMuteStateChanged" => {
            if let Some(i) = st.inputs.get_mut(&name("inputName")) {
                i.1 = e["inputMuted"] == true;
                put_input(desk, &name("inputName"), *i);
            }
        }
        "InputVolumeChanged" => {
            if let Some(i) = st.inputs.get_mut(&name("inputName")) {
                i.0 = e["inputVolumeMul"].as_f64().unwrap_or(0.0);
                put_input(desk, &name("inputName"), *i);
            }
        }
        "RecordStateChanged" => {
            flag(desk, "record", e["outputActive"] == true || e["outputState"] == "OBS_WEBSOCKET_OUTPUT_PAUSED");
            flag(desk, "pause", e["outputState"] == "OBS_WEBSOCKET_OUTPUT_PAUSED");
        }
        "StreamStateChanged" => flag(desk, "stream", e["outputActive"] == true),
        "VirtualcamStateChanged" => flag(desk, "virtualcam", e["outputActive"] == true),
        "ReplayBufferStateChanged" => flag(desk, "replay", e["outputActive"] == true),
        "SceneItemEnableStateChanged" => {
            let (scene, on) = (name("sceneName"), e["sceneItemEnabled"] == true);
            for ((s, source), item) in st.items.iter_mut().filter(|((s, _), i)| *s == scene && Some(i.0) == e["sceneItemId"].as_i64()) {
                item.1 = on;
                flag(desk, &format!("show:{s}|{source}"), on);
            }
        }
        "SceneListChanged" | "SceneNameChanged" | "InputCreated" | "InputRemoved" | "InputNameChanged" | "SceneItemCreated" | "SceneItemRemoved" | "CurrentSceneCollectionChanged" => return true,
        _ => {}
    }
    false
}

fn answer(desk: &Desk, ws: &mut Ws, st: &mut State, d: &Json) -> io::Result<()> {
    let kind = d["requestType"].as_str().unwrap_or("");
    let about = d["requestId"].as_str().and_then(|i| i.split_once(':')).map_or("", |i| i.1).to_string();
    let r = &d["responseData"];
    if d["requestStatus"]["result"] != true {
        // Quellen ohne Ton und ein abgeschalteter Wiedergabepuffer sind normal
        if !kind.starts_with("Get") {
            eprintln!("OBS, {kind}: {}", d["requestStatus"]["comment"].as_str().unwrap_or("abgelehnt"));
        }
        return Ok(());
    }
    let active = r["outputActive"] == true;
    match kind {
        "GetSceneList" => {
            let list = r["scenes"].as_array().cloned().unwrap_or_default();
            // OBS nennt die unterste Szene zuerst
            st.scenes = list.iter().rev().filter_map(|s| s["sceneName"].as_str().map(Into::into)).collect();
            st.scene = r["currentProgramSceneName"].as_str().unwrap_or("").into();
            st.items.clear();
            put_scene(desk, st);
            desk.edit(|i| { i.scenes = st.scenes.clone(); i.sources.clear() });
            for s in st.scenes.clone() {
                request(ws, st, "GetSceneItemList", json!({ "sceneName": s }))?;
            }
        }
        "GetSceneItemList" => {
            for i in r["sceneItems"].as_array().into_iter().flatten() {
                if let (Some(source), Some(id)) = (i["sourceName"].as_str(), i["sceneItemId"].as_i64()) {
                    let on = i["sceneItemEnabled"] == true;
                    st.items.insert((about.clone(), source.into()), (id, on));
                    flag(desk, &format!("show:{about}|{source}"), on);
                }
            }
            desk.edit(|i| i.sources = st.items.keys().cloned().collect());
        }
        "GetInputList" => {
            st.inputs.clear();
            desk.edit(|i| i.inputs.clear());
            for i in r["inputs"].as_array().into_iter().flatten().filter_map(|i| i["inputName"].as_str()) {
                request(ws, st, "GetInputVolume", json!({ "inputName": i }))?;
            }
        }
        "GetInputVolume" => {
            st.inputs.insert(about.clone(), (r["inputVolumeMul"].as_f64().unwrap_or(0.0), false));
            request(ws, st, "GetInputMute", json!({ "inputName": about }))?;
        }
        "GetInputMute" => {
            if let Some(i) = st.inputs.get_mut(&about) {
                i.1 = r["inputMuted"] == true;
                put_input(desk, &about, *i);
                desk.edit(|i| i.inputs = st.inputs.keys().cloned().collect());
            }
        }
        "GetRecordStatus" => {
            flag(desk, "record", active);
            flag(desk, "pause", r["outputPaused"] == true);
        }
        "GetStreamStatus" => flag(desk, "stream", active),
        "GetVirtualCamStatus" => flag(desk, "virtualcam", active),
        "GetReplayBufferStatus" => flag(desk, "replay", active),
        _ => {}
    }
    Ok(())
}

/// off: None schaltet um, sonst gezielt aus oder ein
fn trigger(ws: &mut Ws, st: &mut State, what: &str, off: Option<bool>) -> io::Result<()> {
    let both = |name: &str| match off { None => format!("Toggle{name}"), Some(true) => format!("Stop{name}"), Some(false) => format!("Start{name}") };
    match what.split_once(':') {
        None => {
            let kind = match what {
                "record" => both("Record"),
                "stream" => both("Stream"),
                "virtualcam" => both("VirtualCam"),
                "replay" => both("ReplayBuffer"),
                "pause" => "ToggleRecordPause".into(),
                "save" => "SaveReplayBuffer".into(),
                _ => return Ok(()),
            };
            request(ws, st, &kind, json!({}))
        }
        Some(("scene", name)) => request(ws, st, "SetCurrentProgramScene", json!({ "sceneName": name })),
        Some(("input", name)) => match off {
            Some(off) => request(ws, st, "SetInputMute", json!({ "inputName": name, "inputMuted": off })),
            None => request(ws, st, "ToggleInputMute", json!({ "inputName": name })),
        },
        Some(("show", both)) => {
            let Some(((scene, _), (id, on))) = st.items.iter().find(|((s, q), _)| both == format!("{s}|{q}")).map(|(k, v)| (k.clone(), *v)) else {
                eprintln!("OBS: Quelle {both} gibt es nicht");
                return Ok(());
            };
            request(ws, st, "SetSceneItemEnabled", json!({ "sceneName": scene, "sceneItemId": id, "sceneItemEnabled": off.map_or(!on, |o| !o) }))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn password_and_address() {
        // Gegenprobe mit Python berechnet
        assert_eq!(super::auth("supersecretpassword", "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="), include_str!("../../tests/obs_auth.txt").trim());
        assert_eq!(super::url("localhost"), "ws://localhost:4455");
        assert_eq!(super::url("ws://10.0.0.5:4444/"), "ws://10.0.0.5:4444");
    }
}
