#!/usr/bin/env bash
# Baut dist/stream-xl-linux.sh: Programm und Installer in einer Datei
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
cargo build --release
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
mkdir -p dist "$T/stream-xl"
cp target/release/stream-xl linux/install.sh linux/hercules-audio.sh linux/hercules-test.sh assets/icon.png assets/config.toml "$T/stream-xl/"
cat >dist/stream-xl-linux.sh <<'H'
#!/usr/bin/env bash
# Stream XL fuer Arch und CachyOS (x86_64) - alles in einer Datei. Ohne sudo starten.
#   bash stream-xl-linux.sh             installieren oder aktualisieren
#   bash stream-xl-linux.sh test        gefuehrter Tontest
#   bash stream-xl-linux.sh uninstall   entfernen
# Liegt eine hercules-config.toml daneben, wird deine Belegung uebernommen.
set -euo pipefail
[ "$(id -u)" -ne 0 ] || { echo "Bitte ohne sudo starten." >&2; exit 1; }
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DIR="$(mktemp -d)"; trap 'rm -rf "$DIR"' EXIT
sed '1,/^__DATEN__$/d' "${BASH_SOURCE[0]}" | base64 -d | tar xJ -C "$DIR"
export HERCULES_CONFIG="$HERE/hercules-config.toml"
case "${1:-install}" in
  install) bash "$DIR/stream-xl/install.sh" 2>&1 | tee "$HOME/stream-xl-install.txt" ;;
  test) bash "$DIR/stream-xl/hercules-test.sh" ;;
  uninstall) bash "$DIR/stream-xl/install.sh" uninstall ;;
  *) echo "Unbekannt: $1 (install, test, uninstall)" >&2; exit 1 ;;
esac
exit 0
__DATEN__
H
tar cJf - --owner=0 --group=0 -C "$T" stream-xl | base64 >>dist/stream-xl-linux.sh
ls -l dist/stream-xl-linux.sh
