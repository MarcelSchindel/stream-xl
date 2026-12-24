# Stream XL

Inoffizielle Linux-App für das **Hercules Stream 200 XLR**. Sie steuert Display, Regler und Tasten, zeigt Live-Pegel und verteilt den Ton deiner Programme auf die Kanäle des Geräts.

![Stream XL](docs/app.png)

Kein Produkt von Hercules oder Guillemot. Benutzung auf eigene Gefahr.

## Was geht

- 4 Regler, 4 Tasten und das Display auf beliebig vielen Seiten frei belegen
- Lautstärke von Gerätekanälen, einzelnen Programmen oder Standardgeräten regeln
- Programme und Aktionen per Ziehen auf Regler und Tasten legen
- Tasten: Programme starten, Webseiten öffnen, Medien steuern, stumm schalten, Seite wechseln, mehrere Aktionen nacheinander, langes Drücken
- Eigene Texte, Farben, Bilder und die Symbole installierter Programme (stumm werden sie grau)
- Programme automatisch auf einen Kanal legen, zum Beispiel Discord immer auf Chat

## Stand

| Bereich | Stand |
| --- | --- |
| Steuerprotokoll | bytegleich mit der Python-Fassung, die am echten Gerät läuft |
| Rust-Dienst und App | läuft am echten Gerät in einer CachyOS-VM (VMware) |
| Ton direkt über das Gerät | noch nicht bestätigt, bisher nur über den VM-Modus |

Gemessen in dieser VM mit 4 Kernen (100 % = ein Kern): Dienst 0,9 % CPU und 5 MB, App-Fenster 1,8 % CPU und 32 MB.

## Installieren

Arch oder CachyOS, ohne `sudo` starten:

```sh
cargo build --release
bash linux/install.sh
```

Entfernen: `bash linux/install.sh uninstall`

`linux/paket.sh` baut alles in eine einzelne Datei `dist/stream-xl-linux.sh`.

Zum Bauen: Rust 1.92 oder neuer, `libpulse`, `pkgconf`.

## Bedienung

| Befehl | Wirkung |
| --- | --- |
| `stream-xl` | App öffnen |
| `stream-xl service` | Dienst, startet sonst systemd |
| `stream-xl check` | Konfiguration prüfen |

Die App speichert Änderungen sofort in `~/.config/hercules-stream/config.toml`. Alle Möglichkeiten der Datei stehen in [assets/config.toml](assets/config.toml).

## Aufbau

| Datei | Aufgabe |
| --- | --- |
| `src/proto.rs` | Nachrichten an das Gerät, siehe [docs/PROTOKOLL.md](docs/PROTOKOLL.md) |
| `src/device.rs` | USB |
| `src/service.rs` | Dienst: verbindet Gerät, Ton und App |
| `src/audio.rs` | PipeWire über dessen PulseAudio-Schnittstelle |
| `src/paint.rs` | Bilder für das Display |
| `src/gui/` | Oberfläche |
| `src/sim.rs` | simuliertes Gerät |

Ohne Gerät entwickeln: `STREAM_XL_SIM=/tmp/sim stream-xl service`, dann zum Beispiel `echo "dreh 1 24" >> /tmp/sim/ein`. Mit `bild` landet das Display in `/tmp/sim/display.png`.

Schriften und Symbole anderer stehen in [assets/LIZENZEN.md](assets/LIZENZEN.md).
