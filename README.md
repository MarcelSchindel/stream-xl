<div align="center">

<img src="assets/icon.png" width="96" alt="">

# Stream XL

**Die Linux-App für das Hercules Stream 200 XLR**

[![Paket](https://github.com/MarcelSchindel/stream-xl/actions/workflows/paket.yml/badge.svg)](https://github.com/MarcelSchindel/stream-xl/actions/workflows/paket.yml)
[![Version](https://img.shields.io/github/v/release/MarcelSchindel/stream-xl?label=Version&color=2fc4b2)](https://github.com/MarcelSchindel/stream-xl/releases/latest)
![Arch und CachyOS](https://img.shields.io/badge/Arch%20%7C%20CachyOS-1793d1?logo=archlinux&logoColor=white)

<img src="docs/app.png" width="820" alt="Stream XL mit Mixer, Live-Pegeln und Tasten">

</div>

## Funktionen

| | |
| --- | --- |
| 🎚️ **Mixer** | Live-Pegel und Lautstärke für Kanäle, Programme und Mikrofon |
| 🖱️ **Ziehen statt Tippen** | Programme und Aktionen einfach auf Regler und Tasten legen |
| 🎨 **Eigenes Display** | Seiten, Farben, Bilder und die Symbole deiner Programme |
| 🔀 **Feste Kanäle** | Discord immer auf Chat, Spotify immer auf Music |
| 🔌 **Verbindungen** | Discord, OBS, Home Assistant und Twitch |
| ⚡ **Sparsam** | In Rust geschrieben, der Dienst braucht rund 1 % eines CPU-Kerns |

## Installieren

Für Arch und CachyOS. Paket unter [Releases](https://github.com/MarcelSchindel/stream-xl/releases/latest) herunterladen, dann:

```sh
sudo pacman -U stream-xl-x86_64.pkg.tar.zst
```

**Stream XL** im Startmenü öffnen, fertig. Den Rest richtet die App beim ersten Start ein.

<details>
<summary>Aktualisieren, entfernen, selbst bauen</summary>

```sh
sudo pacman -U stream-xl-x86_64.pkg.tar.zst   # aktualisieren, die Belegung bleibt

stream-xl unsetup                             # Dienst und Tonkanäle entfernen
sudo pacman -R stream-xl

cd linux && makepkg -si                       # aus dem Quellcode bauen
```

</details>

## Verbindungen

| | Auf Tasten und Reglern |
| --- | --- |
| **Discord** | Mikro, Kopfhörer, Lautstärke, auflegen |
| **OBS** | Szenen, Quellen, Aufnahme, Stream, Lautstärke |
| **Home Assistant** | Licht (auch Hue), Schalter, Szenen, Rollläden |
| **Twitch** | Clip, Marker, Chatnachricht |

Eingerichtet wird alles in der App unter **Verbindungen**. Zugangsdaten bleiben auf deinem Rechner.

## Stand

- ✅ Display, Regler, Tasten und Pegel am echten Gerät (CachyOS in VMware)
- ✅ OBS und Home Assistant gegen die echten Programme getestet
- 🧪 Discord und Twitch bisher nur gegen nachgebildete Schnittstellen
- 🧪 Ton direkt über das Gerät, ohne VM

## Für Entwickler

[Steuerprotokoll](docs/PROTOKOLL.md) · [Alle Einstellungen](assets/config.toml) · [Fremde Lizenzen](assets/LIZENZEN.md)

```sh
STREAM_XL_SIM=/tmp/sim cargo run -- service   # ohne Gerät starten
echo "dreh 1 24" >> /tmp/sim/ein              # Regler 1 drehen
```

<sub>Inoffizielles Projekt, nicht mit Hercules oder Guillemot verbunden.</sub>
