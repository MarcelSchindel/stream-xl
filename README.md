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
| 🔀 **Feste Kanäle** | Programme landen automatisch auf ihrem Kanal, etwa Discord auf Chat |
| 🔌 **Verbindungen** | Discord, OBS, Home Assistant und Twitch |
| 🛠️ **Entwicklermodus** | Rohwerte, Nachrichten und Diagnosedatei zur Fehlersuche |
| ⬆️ **Updates** | Neue Versionen direkt in der App installieren |
| ⚡ **Sparsam** | In Rust geschrieben, der Dienst braucht rund 1 % eines CPU-Kerns |

## Installieren

Für Arch und CachyOS:

```sh
curl -LO https://github.com/MarcelSchindel/stream-xl/releases/latest/download/stream-xl-x86_64.pkg.tar.zst
sudo pacman -U stream-xl-x86_64.pkg.tar.zst
```

**Stream XL** im Startmenü öffnen, fertig. Den Rest richtet die App beim ersten Start ein.

<details>
<summary>Entfernen, selbst bauen</summary>

```sh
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
| **Home Assistant** | Licht (auch Hue), Schalter, Szenen, Medienplayer, Rollläden, Skripte |
| **Twitch** | Clip, Marker, Chatnachricht |
| **Spotify und Co.** | Play/Pause, Titel wechseln, Lautstärke, ganz ohne Einrichtung |

Eingerichtet wird alles in der App unter **Verbindungen**, jeweils mit kurzer Anleitung.
Zugangsdaten liegen nur auf deinem Rechner, lesbar nur für deinen Benutzer.

## Stand

| | |
| --- | --- |
| ✅ | Display, Regler, Tasten und Pegel am echten Gerät |
| ✅ | Ton und Mikrofon direkt über das Gerät |
| ✅ | Creator- und Audience-Mix, wahlweise mit einer oder zwei Skalen |
| ✅ | Discord, OBS, Home Assistant und Twitch verbunden |
| 🚧 | Quelle für den Line Out wählen |

## Für Entwickler

[Steuerprotokoll](docs/PROTOKOLL.md) · [Alle Einstellungen](assets/config.toml) · [Fremde Lizenzen](assets/LIZENZEN.md)

```sh
STREAM_XL_SIM=/tmp/sim cargo run -- service   # ohne Gerät starten
echo "dreh 1 24" >> /tmp/sim/ein              # Regler 1 drehen
```

<sub>Inoffizielles Projekt, nicht mit Hercules oder Guillemot verbunden.</sub>
