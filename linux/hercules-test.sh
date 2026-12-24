#!/usr/bin/env bash
# Gefuehrter Tontest fuer das Hercules Stream 200 XLR ohne VM.
# Schreibt ein Protokoll ohne Tonaufnahmen und ohne Seriennummer.
set -uo pipefail
export LC_ALL=C
LOG="$HOME/hercules-tontest.txt"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
NODE='usb-Hercules_Hercules_Stream_200_XLR'
pactl() { timeout 5 "$(type -P pactl)" "$@"; }
: >"$LOG"
say() { echo "$*" | tee -a "$LOG"; }
ask() { # Frage -> ja/nein ins Protokoll
  local a; read -r -p "    $1 (j/n) " a || a="?"
  case "$a" in [jJyY]*) echo "    $1 ja" >>"$LOG"; return 0 ;; *) echo "    $1 NEIN" >>"$LOG"; return 1 ;; esac
}

say "=== Hercules-Tontest ==="
systemd-detect-virt -q --vm 2>/dev/null && { say "Das hier ist eine VM. Der Test ist nur ohne VM sinnvoll."; exit 1; }
OUT="$(pactl list short sinks | awk -v m="alsa_output.$NODE" 'index($2,m) && !f {print $2; f=1}')"
IN="$(pactl list short sources | awk -v m="alsa_input.$NODE" 'index($2,m) && !f {print $2; f=1}')"
say "Ausgang: $([ -n "$OUT" ] && echo gefunden || echo FEHLT)" ; say "Eingang: $([ -n "$IN" ] && echo gefunden || echo FEHLT)"

echo
echo "Kopfhoerer ans Hercules anschliessen und den GROSSEN Regler erst leise, dann passend drehen."
read -r -p "Bereit? Enter " _

python3 - "$TMP/tone.wav" <<'P'
import sys, wave, math, struct
with wave.open(sys.argv[1], "wb") as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000)
    out = bytearray()
    for ch in (0, 1):
        for i in range(48000):
            v = int(3000 * math.sin(2 * math.pi * 440 * i / 48000) * min(1, i / 2000, (48000 - i) / 2000))
            out += struct.pack("<hh", v if ch == 0 else 0, v if ch == 1 else 0)
    w.writeframes(bytes(out))
P
say; say "--- 1. Wiedergabe"
for c in system:System game:Game music:Music chat:Chat aux:Aux; do
  echo "  ${c#*:}: erst links, dann rechts"
  timeout 8 pw-play --target "hercules.${c%%:*}" "$TMP/tone.wav" 2>>"$LOG"; rc=$?
  say "  ${c#*:}: Code $rc $([ $rc -eq 124 ] && echo '(haengt)')"
  ask "${c#*:} sauber gehoert, links und rechts richtig?"
done

say; say "--- 2. Dauerton, 10 Sekunden"
echo "  Dreh waehrenddessen Regler 1 (System) leiser und lauter und druecke ihn einmal."
for _ in 1 2 3 4 5; do timeout 6 pw-play --target hercules.system "$TMP/tone.wav" 2>>"$LOG"; done
ask "Ton ohne Knacken und Aussetzer?"
ask "Regler 1 aendert die Lautstaerke?"
ask "Druecken schaltet stumm?"

say; say "--- 3. Eingaenge, 6 Sekunden (es wird nur der Pegel gemessen)"
echo "  Sprich nach Enter ganz normal ins Mikrofon."
read -r -p "  Bereit? Enter " _
timeout 6 parec -d "$IN" --format=s16le --rate=16000 --channels=10 --channel-map=aux0,aux1,aux2,aux3,aux4,aux5,aux6,aux7,aux8,aux9 >"$TMP/in.raw" 2>>"$LOG"
python3 - "$TMP/in.raw" <<'P' | tee -a "$LOG"
import array, math, sys
raw = open(sys.argv[1], "rb").read()
data = array.array("h", raw[:len(raw) // 20 * 20])
print(f"  Aufgenommen: {len(data) / 160000:.1f} s")
for i, name in enumerate(("Audience-Mix", "Creator-Mix", "Mikrofon XLR", "Line In", "Aux")):
    cells = []
    for c in (2 * i, 2 * i + 1):
        x = data[c::10]
        peak = max((abs(v) for v in x), default=0)
        cells.append("still" if not peak else f"{20 * math.log10(peak / 32768):.0f} dB")
    print(f"  {name:13} links {cells[0]:>7}   rechts {cells[1]:>7}")
P

{
  echo; echo "--- System"
  uname -r; pipewire --version | tail -1; wireplumber --version | tail -1
  pactl get-default-sink; pactl get-default-source
  pactl list short sinks; pactl list short sources
  cat /proc/asound/card*/stream0
  journalctl --user -u stream-xl -n 15 --no-pager -o cat
  journalctl --user -u pipewire -u wireplumber -n 25 --no-pager -o cat
  journalctl -k --no-pager -o cat | grep -iE '06f8|hercules|usb.*(audio|error|reset)|xhci.*(warn|error)' | grep -vi serial | tail -20
} 2>&1 | sed -E "s/(${NODE}_)[^ .]*(-[0-9]{2})/\1XXXX\2/g" >>"$LOG"
echo
echo "Fertig. Protokoll: $LOG"
echo "Lade diese Datei im Chat hoch (Firefox im Live-System)."
