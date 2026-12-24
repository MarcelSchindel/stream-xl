#!/usr/bin/env bash
# Hercules Stream 200 XLR - Kanaele unter PipeWire als einzelne Geraete anlegen.
# Ohne sudo starten:
#   bash hercules-audio.sh           einrichten
#   bash hercules-audio.sh test      Testton nacheinander auf allen Ausgaengen
#   bash hercules-audio.sh check     prueft, ob der Ton laeuft, und waehlt sonst einen anderen Ausgang
#   bash hercules-audio.sh remove    alles rueckgaengig machen
set -euo pipefail
export LC_ALL=C

CONF="${XDG_CONFIG_HOME:-$HOME/.config}/pipewire/pipewire.conf.d/60-hercules-stream200.conf"
WPCONF="${XDG_CONFIG_HOME:-$HOME/.config}/wireplumber/wireplumber.conf.d/60-hercules-vm.conf"
MATCH='usb-Hercules_Hercules_Stream_200_XLR'

# Name|Anzeige|linker Kanal|rechter Kanal (Reihenfolge aus den USB-Deskriptoren)
SINKS=("system|System|0|1" "game|Game|2|3" "music|Music|4|5" "chat|Chat|6|7" "aux|Aux|8|9")
SOURCES=("audience|Audience Mix|0|1" "creator|Creator Mix|2|3" "mic|Microphone|4|5" "linein|Line In|6|7" "auxin|Aux In|8|9")

die() { echo "Fehler: $*" >&2; exit 1; }
[ "$(id -u)" -ne 0 ] || die "Bitte ohne sudo starten."
for c in pactl pw-play python3; do command -v "$c" >/dev/null || die "$c fehlt"; done

# Haengt der Tondienst, soll kein Aufruf ewig warten
pactl() { timeout 5 "$(type -P pactl)" "$@"; }
# In einer VM kommt der USB-Tonstrom nicht zuverlaessig durch und kann PipeWire blockieren.
# Erzwingen mit HERCULES_AUDIO=hardware oder HERCULES_AUDIO=vm
use_vm() {
  case "${HERCULES_AUDIO:-auto}" in
    vm) return 0 ;;
    hardware) return 1 ;;
    *) systemd-detect-virt -q --vm 2>/dev/null ;;
  esac
}

find_name() { pactl list short "$1" | awk -v m="$2" 'index($2, m) && !f { print $2; f=1 }'; }
wait_name() { # Typ, Muster
  local n=""
  for _ in $(seq 40); do
    n="$(find_name "$1" "$2" 2>/dev/null || true)"
    [ -n "$n" ] && { echo "$n"; return 0; }
    sleep 0.25
  done
  return 1
}
restart_pw() { timeout 25 systemctl --user restart pipewire.service pipewire-pulse.service wireplumber.service; }

setup_vm() {
  local e id name alt
  echo "VM erkannt: Die Kanaele werden ueber die Soundkarte der VM ausgegeben, Tasten und Display bleiben am Hercules."
  mkdir -p "$(dirname "$CONF")" "$(dirname "$WPCONF")"
  cat >"$WPCONF" <<X
# Erzeugt von hercules-audio.sh: Hercules in der VM nicht als Soundkarte verwenden
monitor.alsa.rules = [
  { matches = [ { device.name = "~alsa_card.$MATCH*" } ]
    actions = { update-props = { device.disabled = true } }
  }
  # Grosszuegige Puffer, sonst stottert der Ton der virtuellen Soundkarte
  { matches = [ { node.name = "~alsa_output.*" } ]
    actions = { update-props = { api.alsa.period-size = 1024 api.alsa.headroom = 8192 session.suspend-timeout-seconds = 0 } }
  }
]
X
  {
    cat <<'X'
# Erzeugt von hercules-audio.sh (VM-Modus)
context.properties = {
  default.clock.quantum = 2048
  default.clock.min-quantum = 2048
  default.clock.max-quantum = 8192
}
context.properties.rules = [
  { matches = [ { cpu.vm.name = !null } ]
    actions = { update-props = { default.clock.quantum = 2048 default.clock.min-quantum = 2048 } }
  }
]
X
    echo "context.modules = ["
    for e in "${SINKS[@]}"; do
      IFS='|' read -r id name _ <<<"$e"
      cat <<X
  { name = libpipewire-module-loopback
    args = {
      node.description = "Hercules $name"
      capture.props = { node.name = "hercules.$id" media.class = "Audio/Sink" audio.position = [ FL FR ] }
      playback.props = { node.name = "hercules.$id.out" audio.position = [ FL FR ] node.passive = true }
    }
  }
X
    done
    echo "]"
  } >"$CONF"
  if ! restart_pw || ! wait_name sinks hercules.system >/dev/null; then
    echo "VM-NEUSTART noetig: Der Tondienst haengt noch am Hercules."
    return 0
  fi
  alt="$(wait_other)" || { echo "WARNUNG: Keine Soundkarte in der VM gefunden."; return 0; }
  pactl set-default-sink "$alt"
  echo "Fertig. Standardausgang: $alt"
}

other_sink() { pactl list short sinks | awk 'tolower($2) !~ /hercules/ && !f { print $2; f=1 }'; }
wait_other() {
  local n=""
  for _ in $(seq 40); do
    n="$(other_sink 2>/dev/null || true)"
    [ -n "$n" ] && [ "$n" != auto_null ] && { echo "$n"; return 0; }
    sleep 0.25
  done
  return 1
}

setup() {
  local card out in
  if use_vm; then setup_vm; return; fi
  if [ -f "$WPCONF" ]; then rm -f "$WPCONF"; restart_pw; fi
  card="$(wait_name cards "alsa_card.$MATCH")" || die "Hercules nicht gefunden. In VMware verbunden?"
  # Pro Audio reicht alle 10 Kanaele einzeln und unveraendert durch
  pactl set-card-profile "$card" pro-audio
  out="$(wait_name sinks "alsa_output.$MATCH")" || die "Kein Ausgang im Profil Pro Audio"
  in="$(wait_name sources "alsa_input.$MATCH")" || die "Kein Eingang im Profil Pro Audio"

  mkdir -p "$(dirname "$CONF")"
  {
    echo "# Erzeugt von hercules-audio.sh"
    echo "context.modules = ["
    local e id name l r
    for e in "${SINKS[@]}"; do
      IFS='|' read -r id name l r <<<"$e"
      cat <<X
  { name = libpipewire-module-loopback
    args = {
      node.description = "Hercules $name"
      capture.props = { node.name = "hercules.$id" media.class = "Audio/Sink" audio.position = [ FL FR ] }
      playback.props = { node.name = "hercules.$id.out" audio.position = [ AUX$l AUX$r ] target.object = "$out"
        stream.dont-remix = true node.passive = true node.dont-fallback = true }
    }
  }
X
    done
    for e in "${SOURCES[@]}"; do
      IFS='|' read -r id name l r <<<"$e"
      cat <<X
  { name = libpipewire-module-loopback
    args = {
      node.description = "Hercules $name"
      capture.props = { node.name = "hercules.$id.in" audio.position = [ AUX$l AUX$r ] target.object = "$in"
        stream.dont-remix = true node.passive = true node.dont-fallback = true }
      playback.props = { node.name = "hercules.$id" media.class = "Audio/Source" audio.position = [ FL FR ] }
    }
  }
X
    done
    echo "]"
  } >"$CONF"

  restart_pw
  wait_name sinks hercules.system >/dev/null || die "Virtuelle Geraete fehlen. Log: journalctl --user -u pipewire -n 50"
  # Profil nach dem Neustart sicherstellen
  card="$(wait_name cards "alsa_card.$MATCH")" && pactl set-card-profile "$card" pro-audio
  pactl set-default-sink hercules.system
  pactl set-default-source "hercules.${HERCULES_MIC:-linein}"
  echo "Fertig. Ausgaenge und Eingaenge:"
  { pactl list short sinks; pactl list short sources; } | awk '$2 ~ /^hercules\.[a-z]+$/ { print "  " $2 }'
  echo "Weiter mit: stream-xl tontest"
}

# Nimmt ein Ausgang den Ton nicht ab, bleiben Videos nach einer Sekunde stehen.
check() {
  local alt rc=0
  WAV="$(mktemp --suffix=.wav)"; trap 'rm -f "$WAV"' EXIT
  python3 - "$WAV" <<'P'
import sys, wave
with wave.open(sys.argv[1], "wb") as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000)
    w.writeframes(bytes(4 * 96000))
P
  timeout 8 pw-play --target hercules.system "$WAV" >/dev/null 2>&1 || rc=$?
  if [ "$rc" -eq 0 ]; then
    echo "Ton laeuft: Die Kanaele nehmen Daten ab."
    return 0
  fi
  if ! pactl info >/dev/null 2>&1; then
    echo "WARNUNG: Der Tondienst antwortet nicht."
    return 0
  fi
  echo "WARNUNG: Das Hercules nimmt gerade keinen Ton ab (Code $rc)."
  alt="$(other_sink)"
  if [ -n "$alt" ]; then
    pactl set-default-sink "$alt"
    pactl list short sink-inputs | awk '{ print $1 }' | while read -r i; do pactl move-sink-input "$i" "$alt" 2>/dev/null || true; done
    echo "Standardausgang ist jetzt: $alt"
  fi
  echo "--- Diagnose"
  grep -hE 'Status|Momentary|Feedback' /proc/asound/card*/stream0 2>/dev/null || true
  journalctl --user -u pipewire -n 8 --no-pager -o cat 2>/dev/null || true
  journalctl -k -n 200 --no-pager -o cat 2>/dev/null | grep -iE 'usb|xhci|snd' | tail -n 8 || true
  return 0
}

run_test() {
  local e id name
  WAV="$(mktemp --suffix=.wav)"; trap 'rm -f "$WAV"' EXIT
  python3 - "$WAV" <<'P'
import sys, wave, math, struct
with wave.open(sys.argv[1], "wb") as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000)
    # erst links, dann rechts, bewusst leise
    for ch in (0, 1):
        for i in range(48000):
            v = int(3000 * math.sin(2 * math.pi * 440 * i / 48000))
            w.writeframesraw(struct.pack("<hh", v if ch == 0 else 0, v if ch == 1 else 0))
P
  for e in "${SINKS[@]}"; do
    IFS='|' read -r id name _ <<<"$e"
    find_name sinks "hercules.$id" | grep -q . || die "hercules.$id fehlt, erst einrichten"
    echo "Testton auf: $name (links, dann rechts)"
    pw-play --target "hercules.$id" "$WAV"
    sleep 1
  done
}

remove() {
  rm -f "$CONF" "$WPCONF"
  restart_pw || true
  sleep 2
  local alt; alt="$(other_sink)"
  [ -z "$alt" ] || pactl set-default-sink "$alt"
  echo "Entfernt."
}

case "${1:-setup}" in
  setup) setup ;;
  test) run_test ;;
  check) check ;;
  remove) remove ;;
  *) die "Unbekannt: $1 (setup, test, check, remove)" ;;
esac
