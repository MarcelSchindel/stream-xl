#!/usr/bin/env bash
# Richtet Stream XL fuer den angemeldeten Benutzer ein. Die App ruft das beim ersten Start selbst auf.
#   stream-xl setup      einrichten oder reparieren
#   stream-xl unsetup    Dienst und Tonkanaele wieder entfernen
set -uo pipefail
[ "$(id -u)" -ne 0 ] || { echo "Bitte ohne sudo starten." >&2; exit 1; }
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
CFG="$CONF/hercules-stream"
MARK="$CFG/eingerichtet"
APPS="$HOME/.local/share/applications"

if [ "${1:-}" = remove ]; then
  systemctl --user disable --now stream-xl.service 2>/dev/null
  bash "$HERE/hercules-audio.sh" remove
  rm -f "$MARK"
  echo "Dienst und Tonkanaele sind entfernt. Deine Belegung liegt noch in $CFG"
  exit 0
fi

mkdir -p "$CFG"
# Dateien der frueheren Installation im Benutzerordner haetten Vorrang vor dem Paket
if grep -qs "^Exec=$HOME/.local/bin/stream-xl" "$APPS/stream-xl.desktop"; then
  systemctl --user disable --now stream-xl.service 2>/dev/null
  rm -f "$HOME/.local/bin/stream-xl" "$CONF/systemd/user/stream-xl.service" "$APPS/stream-xl.desktop" \
    "$HOME/.local/share/icons/hicolor/256x256/apps/stream-xl.png" \
    "$HOME/.local/share/stream-xl/hercules-audio.sh" "$HOME/.local/share/stream-xl/hercules-test.sh"
  rmdir "$HOME/.local/share/stream-xl" 2>/dev/null
  echo "Fruehere Installation im Benutzerordner ersetzt"
fi
# Zwei Dienste koennen das Geraet nicht gleichzeitig steuern
systemctl --user disable --now hercules-stream.service 2>/dev/null
OLD="$APPS/hercules-stream.desktop"
if [ -f "$OLD" ] && ! grep -q '^NoDisplay=' "$OLD"; then echo 'NoDisplay=true' >>"$OLD"; fi
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1

if [ ! -f "$CFG/config.toml" ]; then
  if [ -f "${HERCULES_CONFIG:-}" ]; then cp "$HERCULES_CONFIG" "$CFG/config.toml"; else cp "$HERE/config.toml" "$CFG/config.toml"; fi
fi
cp "$HERE/config.toml" "$CFG/config.beispiel.toml"

RC=0
bash "$HERE/hercules-audio.sh" || RC=$?
[ "$RC" -ne 0 ] || bash "$HERE/hercules-audio.sh" check || true
systemctl --user daemon-reload
systemctl --user enable stream-xl.service || RC=1
systemctl --user restart --no-block stream-xl.service || RC=1
if [ "$RC" -eq 0 ]; then
  touch "$MARK"
  echo "Eingerichtet"
else
  echo "Noch nicht fertig. Hercules anschliessen und noch einmal versuchen."
fi
exit "$RC"
