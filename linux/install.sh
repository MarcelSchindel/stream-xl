#!/usr/bin/env bash
# Stream XL einrichten (Arch, CachyOS). Ohne sudo starten.
#   bash install.sh             installieren oder aktualisieren, deine Konfiguration bleibt
#   bash install.sh uninstall   entfernen
set -euo pipefail
[ "$(id -u)" -ne 0 ] || { echo "Bitte ohne sudo starten." >&2; exit 1; }
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP="$HOME/.local/share/stream-xl"
BIN="$HOME/.local/bin/stream-xl"
CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
CFG="$CONF/hercules-stream"
UNIT="$CONF/systemd/user/stream-xl.service"
DESK="$HOME/.local/share/applications/stream-xl.desktop"
ICON="$HOME/.local/share/icons/hicolor/256x256/apps/stream-xl.png"
RULE=/etc/udev/rules.d/70-hercules-stream200.rules
PKGS=(libpulse pipewire-pulse playerctl xdg-utils python libglvnd libxkbcommon)

if [ "${1:-}" = uninstall ]; then
  systemctl --user disable --now stream-xl.service 2>/dev/null || true
  [ -f "$APP/hercules-audio.sh" ] && bash "$APP/hercules-audio.sh" remove || true
  rm -f "$APP/hercules-audio.sh" "$APP/hercules-test.sh" "$UNIT" "$DESK" "$ICON" "$BIN"
  rmdir "$APP" 2>/dev/null || true
  [ -f "$HOME/.local/share/applications/hercules-stream.desktop" ] && sed -i '/^NoDisplay=true$/d' "$HOME/.local/share/applications/hercules-stream.desktop" || true
  systemctl --user daemon-reload
  sudo rm -f "$RULE"
  echo "Entfernt. Deine Konfiguration liegt noch in $CFG"
  exit 0
fi

PROG=""
for f in "$SRC/stream-xl" "$SRC/../target/release/stream-xl"; do [ -f "$f" ] && { PROG="$f"; break; }; done
[ -n "$PROG" ] || { echo "Programm fehlt. Erst bauen: cargo build --release" >&2; exit 1; }
[ "$(uname -m)" = x86_64 ] || [ -d "$SRC/../target" ] || { echo "Dieses Paket ist nur fuer x86_64." >&2; exit 1; }

echo "==> Pakete und USB-Recht"
if ! pacman -Q "${PKGS[@]}" >/dev/null 2>&1; then
  if [ -d /run/archiso ]; then  # Live-System: niemals das ganze System aktualisieren
    sudo pacman -Sy --needed --noconfirm "${PKGS[@]}"
  else
    sudo pacman -S --needed --noconfirm "${PKGS[@]}" || sudo pacman -Syu --needed --noconfirm "${PKGS[@]}"
  fi
fi
WANT='SUBSYSTEM=="usb", ATTR{idVendor}=="06f8", ATTR{idProduct}=="e054", TAG+="uaccess"'
if [ "$(cat "$RULE" 2>/dev/null)" != "$WANT" ]; then
  echo "$WANT" | sudo tee "$RULE" >/dev/null
  sudo udevadm control --reload
  sudo udevadm trigger --subsystem-match=usb --action=add
  sudo udevadm settle
fi

echo "==> Programm"
if systemctl --user is-enabled --quiet hercules-stream.service 2>/dev/null; then
  # Zwei Dienste koennen das Geraet nicht gleichzeitig steuern
  systemctl --user disable --now hercules-stream.service
  echo "    der alte Dienst hercules-stream ist abgeschaltet"
fi
systemctl --user stop stream-xl.service 2>/dev/null || true
mkdir -p "$APP" "$CFG" "$(dirname "$BIN")" "$(dirname "$UNIT")" "$(dirname "$DESK")" "$(dirname "$ICON")"
install -m 755 "$PROG" "$BIN"
install -m 755 "$SRC/hercules-audio.sh" "$SRC/hercules-test.sh" "$APP/"
for d in "$SRC" "$SRC/../assets"; do
  [ -f "$d/icon.png" ] && install -m 644 "$d/icon.png" "$ICON"
  [ -f "$d/config.toml" ] && install -m 644 "$d/config.toml" "$CFG/config.beispiel.toml"
done
if [ -f "$CFG/config.toml" ]; then
  echo "    deine Belegung bleibt"
elif [ -f "${HERCULES_CONFIG:-}" ]; then
  install -m 644 "$HERCULES_CONFIG" "$CFG/config.toml"
  echo "    uebernehme deine Belegung aus $HERCULES_CONFIG"
else
  install -m 644 "$CFG/config.beispiel.toml" "$CFG/config.toml"
fi
"$BIN" check
cat >"$DESK" <<D
[Desktop Entry]
Type=Application
Name=Stream XL
Comment=Tasten, Regler und Display des Hercules Stream 200 XLR einrichten
Exec=$BIN
Icon=stream-xl
StartupWMClass=stream-xl
Terminal=false
Categories=AudioVideo;Audio;Mixer;
GenericName=Hercules Konfigurator
Keywords=Hercules;Stream;Stream 200 XLR;Mixer;Pegel;
D
# Den Eintrag der alten Fassung nur ausblenden
OLD="$HOME/.local/share/applications/hercules-stream.desktop"
if [ -f "$OLD" ] && ! grep -q '^NoDisplay=' "$OLD"; then echo 'NoDisplay=true' >>"$OLD"; fi
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true

echo "==> Tonkanaele"
AUDIO_LOG="$(mktemp)"
bash "$APP/hercules-audio.sh" 2>&1 | tee "$AUDIO_LOG" || echo "WARNUNG: Ton noch nicht eingerichtet. Hercules verbinden, dann: bash $APP/hercules-audio.sh"
grep -q VM-NEUSTART "$AUDIO_LOG" || bash "$APP/hercules-audio.sh" check || true
rm -f "$AUDIO_LOG"

echo "==> Autostart"
cat >"$UNIT" <<U
[Unit]
Description=Stream XL (Hercules Stream 200 XLR)
After=pipewire-pulse.service wireplumber.service
Conflicts=hercules-stream.service

[Service]
ExecStart=$BIN service
Restart=on-failure
RestartSec=3

[Install]
WantedBy=default.target
U
systemctl --user daemon-reload
systemctl --user enable stream-xl.service
systemctl --user restart --no-block stream-xl.service
sleep 4
echo
systemctl --user is-active --quiet stream-xl.service && echo "Dienst laeuft." || echo "WARNUNG: Dienst laeuft nicht."
journalctl --user -u stream-xl.service -n 15 --no-pager -o cat --since -20s || true
echo
echo "App oeffnen: im Startmenue \"Stream XL\" oder $BIN"
