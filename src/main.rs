//! Stream XL - inoffizielle Linux-App fuer das Hercules Stream 200 XLR
mod audio;
mod config;
mod debug;
mod device;
mod gui;
mod ipc;
mod links;
mod paint;
mod proto;
mod service;
mod sim;

const HELP: &str = "stream-xl            Oberflaeche oeffnen
stream-xl setup      Dienst und Tonkanaele einrichten oder reparieren
stream-xl unsetup    beides wieder entfernen
stream-xl tontest    gefuehrter Tontest
stream-xl service    Dienst starten (macht sonst systemd)
stream-xl check      Konfiguration pruefen
stream-xl --version  Version";

/// Ordner mit den Hilfsskripten
pub fn scripts() -> std::path::PathBuf {
    std::env::var_os("STREAM_XL_DATA").map(Into::into).unwrap_or_else(|| "/usr/share/stream-xl".into())
}

/// Ersetzt diesen Prozess durch ein Skript, damit Rueckfragen im Terminal funktionieren
fn script(name: &str, args: &[&str]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let path = scripts().join(name);
    Err(format!("{}: {}", path.display(), std::process::Command::new("bash").arg(&path).args(args).exec()))
}

fn main() {
    let arg = std::env::args().nth(1);
    let done = match arg.as_deref() {
        Some("service") => service::run(),
        Some("setup") => script("setup.sh", &[]),
        Some("unsetup") => script("setup.sh", &["remove"]),
        Some("tontest") => script("hercules-test.sh", &[]),
        Some("check") => config::Config::load(&config::path()).map(|c| {
            println!("In Ordnung: {} Seite(n): {}", c.pages.len(), c.pages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
        }),
        Some("--version" | "-V") => {
            println!("stream-xl {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        None | Some("gui") => gui::run(),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
