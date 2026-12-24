//! Stream XL - inoffizielle Linux-App fuer das Hercules Stream 200 XLR
mod audio;
mod config;
mod device;
mod gui;
mod ipc;
mod paint;
mod proto;
mod service;
mod sim;

const HELP: &str = "stream-xl            Oberflaeche oeffnen
stream-xl service    Dienst starten (macht sonst systemd)
stream-xl check      Konfiguration pruefen
stream-xl --version  Version";

fn main() {
    let arg = std::env::args().nth(1);
    let done = match arg.as_deref() {
        Some("service") => service::run(),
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
