//! Neue Versionen auf GitHub finden und als pacman-Paket installieren
use super::{App, Note, card, heading, look, soft, sym};
use crate::links::net::{download, http};
use eframe::egui::{self, RichText, Ui};
use serde_json::Value as Json;
use std::io;
use std::process::Command;
use std::time::Duration;

const REPO: &str = "MarcelSchindel/stream-xl";
const FILE: &str = "stream-xl-x86_64.pkg.tar.zst";
const BINARY: &str = "/usr/bin/stream-xl";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    url: String,
    sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Unknown,
    Searching,
    Current,
    Found(Release),
    Loading(Release, u8),
    /// Laeuft in pacman, nach der Passwortabfrage
    Installing(Release),
    Failed(Option<Release>, String),
}

fn numbers(v: &str) -> Option<Vec<u32>> {
    v.trim_start_matches('v').split('.').map(|p| p.parse().ok()).collect()
}

fn newer(new: &str, old: &str) -> bool {
    matches!((numbers(new), numbers(old)), (Some(a), Some(b)) if a > b)
}

/// Adresse der Dateien. Nur zum Testen umstellbar.
fn bases() -> (String, String) {
    match std::env::var("STREAM_XL_UPDATE_URL") {
        Ok(u) => (format!("{u}/latest"), u),
        Err(_) => (format!("https://api.github.com/repos/{REPO}/releases/latest"), format!("https://github.com/{REPO}/releases/download")),
    }
}

/// None, wenn das Release noch kein fertiges Paket hat
fn read(j: &Json, base: &str) -> Option<Release> {
    let asset = j["assets"].as_array()?.iter().find(|a| a["name"] == FILE && a["state"] == "uploaded")?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(&format!("{base}/")))?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:").filter(|h| h.len() == 64)?;
    Some(Release {
        version: j["tag_name"].as_str()?.trim_start_matches('v').into(),
        page: j["html_url"].as_str().unwrap_or("").into(),
        url: url.into(),
        sha256: sha256.to_lowercase(),
    })
}

fn search() -> State {
    let (api, base) = bases();
    match http("GET", &api, &[("User-Agent", "stream-xl"), ("Accept", "application/vnd.github+json")], None, None) {
        Ok((200, j)) => match read(&j, &base) {
            Some(r) if newer(&r.version, env!("CARGO_PKG_VERSION")) => State::Found(r),
            _ => State::Current,
        },
        Ok((404, _)) => State::Current,
        Ok((403 | 429, _)) => State::Failed(None, "GitHub antwortet gerade nicht, bitte später noch einmal".into()),
        Ok((status, _)) => State::Failed(None, format!("GitHub antwortet mit {status}")),
        Err(e) => State::Failed(None, format!("Keine Verbindung zu GitHub: {e}")),
    }
}

fn install(r: &Release, tell: &dyn Fn(State)) -> io::Result<()> {
    let dir = std::env::var_os("XDG_CACHE_HOME").map(Into::into).unwrap_or_else(|| crate::config::home().join(".cache")).join("stream-xl");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(FILE);
    let sum = download(&r.url, &file, &|p| tell(State::Loading(r.clone(), p)))?;
    if sum != r.sha256 {
        let _ = std::fs::remove_file(&file);
        return Err(io::Error::other("Die Datei ist beschädigt angekommen und wurde verworfen"));
    }
    tell(State::Installing(r.clone()));
    // Fragt ueber den Desktop nach dem Passwort
    let out = Command::new("pkexec").args(["/usr/bin/pacman", "-U", "--noconfirm"]).arg(&file).output();
    let out = out.map_err(|e| io::Error::other(format!("pkexec fehlt: {e}")))?;
    match out.status.code() {
        Some(0) => {
            let _ = std::fs::remove_file(&file);
            Ok(())
        }
        Some(126 | 127) => Err(io::Error::other("Abgebrochen, es wurde nichts installiert")),
        _ => {
            let text = String::from_utf8_lossy(&out.stderr).into_owned();
            eprintln!("{text}");
            let line = text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("ohne Meldung").to_string();
            Err(io::Error::other(format!("pacman: {line}")))
        }
    }
}

impl App {
    /// Beim Start und danach einmal am Tag
    pub(super) fn update_tick(&mut self, ctx: &egui::Context) {
        let busy = matches!(self.update, State::Searching | State::Loading(..) | State::Installing(_));
        if self.cfg.updates && !busy && self.searched.is_none_or(|t| t.elapsed() > Duration::from_secs(24 * 3600)) {
            self.search_update(ctx);
        }
    }

    fn search_update(&mut self, ctx: &egui::Context) {
        self.searched = Some(std::time::Instant::now());
        self.update = State::Searching;
        let (note, ctx) = (self.note.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = note.send(Note::Update(search()));
            ctx.request_repaint();
        });
    }

    fn start_update(&mut self, ctx: &egui::Context, r: Release) {
        self.update = State::Loading(r.clone(), 0);
        let (note, ctx) = (self.note.clone(), ctx.clone());
        std::thread::spawn(move || {
            let tell = |s: State| {
                let _ = note.send(Note::Update(s));
                ctx.request_repaint();
            };
            match install(&r, &tell) {
                Ok(()) => {
                    let _ = note.send(Note::Installed);
                    ctx.request_repaint();
                }
                Err(e) => tell(State::Failed(Some(r), e.to_string())),
            }
        });
    }

    /// Dienst erneuern und diese App durch die neue Fassung ersetzen
    pub(super) fn restart(&mut self) {
        use std::os::unix::process::CommandExt;
        if self.edited.take().is_some() {
            self.save();
        }
        for args in [&["--user", "daemon-reload"][..], &["--user", "restart", "--no-block", "stream-xl.service"]] {
            let _ = Command::new("systemctl").args(args).status();
        }
        let e = Command::new(std::env::var("STREAM_XL_BINARY").unwrap_or_else(|_| BINARY.into())).exec();
        self.say(format!("Installiert. Bitte Stream XL schließen und neu öffnen ({e})"));
        self.update = State::Current;
    }

    /// Knopf in der Seitenleiste, nur wenn es etwas gibt
    pub(super) fn update_button(&mut self, ui: &mut Ui) {
        let text = match &self.update {
            State::Found(r) | State::Failed(Some(r), _) => format!("{}  Update auf {}", sym::REFRESH, r.version),
            State::Loading(_, p) => format!("Lade Update … {p} %"),
            State::Installing(_) => "Installiere …".into(),
            _ => return,
        };
        let r = match &self.update {
            State::Found(r) | State::Failed(Some(r), _) => Some(r.clone()),
            _ => None,
        };
        let b = egui::Button::new(RichText::new(text).font(super::semi(13.5)).color(look::TEXT)).fill(egui::Color32::from_rgb(0x1D, 0x6E, 0x66));
        if ui.add_enabled(r.is_some(), b).on_hover_text("Lädt das Paket von GitHub und fragt dann nach deinem Passwort").clicked() {
            self.start_update(ui.ctx(), r.unwrap());
        }
    }

    pub(super) fn update_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            heading(ui, "Updates");
            ui.label(format!("Installiert ist Version {}.", env!("CARGO_PKG_VERSION")));
            match self.update.clone() {
                State::Unknown => {}
                State::Searching => drop(ui.label(soft("Suche …"))),
                State::Current => drop(ui.label(soft("Du hast die neueste Version."))),
                State::Found(r) => drop(ui.label(format!("Version {} ist verfügbar.", r.version))),
                State::Loading(r, p) => drop(ui.add(egui::ProgressBar::new(p as f32 / 100.0).text(format!("Lade {} … {p} %", r.version)))),
                State::Installing(_) => drop(ui.label("Installiere. Der Desktop fragt nach deinem Passwort.")),
                State::Failed(_, e) => drop(ui.label(RichText::new(e).color(look::WARN))),
            }
            let release = match &self.update {
                State::Found(r) | State::Failed(Some(r), _) => Some(r.clone()),
                _ => None,
            };
            let busy = matches!(self.update, State::Searching | State::Loading(..) | State::Installing(_));
            ui.horizontal(|ui| {
                if let Some(r) = release {
                    if ui.button("Jetzt installieren").clicked() {
                        self.start_update(ui.ctx(), r.clone());
                    }
                    if ui.button("Was ist neu?").clicked() {
                        self.command_line(ui.ctx(), "xdg-open", &[&r.page], "Im Browser geöffnet");
                    }
                }
                if ui.add_enabled(!busy, egui::Button::new("Nach Updates suchen")).clicked() {
                    self.search_update(ui.ctx());
                }
            });
            ui.checkbox(&mut self.cfg.updates, "Automatisch nach Updates suchen");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions() {
        assert!(newer("0.10.0", "0.9.9") && newer("v1.0.0", "0.4.0"));
        assert!(!newer("0.4.0", "0.4.0") && !newer("0.3.9", "0.4.0") && !newer("quatsch", "0.4.0"));
    }

    #[test]
    fn only_complete_releases_from_this_repo() {
        let base = "https://github.com/MarcelSchindel/stream-xl/releases/download";
        let make = |url: &str, state: &str| json!({ "tag_name": "v9.0.0", "html_url": "x", "assets": [{ "name": FILE, "state": state, "browser_download_url": url, "digest": format!("sha256:{}", "a".repeat(64)) }] });
        assert_eq!(read(&make(&format!("{base}/v9.0.0/{FILE}"), "uploaded"), base).unwrap().version, "9.0.0");
        assert!(read(&make("https://example.org/x", "uploaded"), base).is_none());
        assert!(read(&make(&format!("{base}/v9.0.0/{FILE}"), "starter"), base).is_none());
        assert!(read(&json!({ "tag_name": "v9.0.0", "assets": [] }), base).is_none());
    }
}
