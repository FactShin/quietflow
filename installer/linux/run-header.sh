#!/bin/sh
# QuietFlow @VERSION@ installer for Linux (@ARCH@): works on any distribution.
#
#   sh @FILE@               install for everyone (asks for your password)
#   sh @FILE@ --user        install just for you, no password
#   sh @FILE@ --uninstall   remove QuietFlow
#   sh @FILE@ --extract     only unpack the files into the current folder
#
# Everything is inside, including offline speech recognition (Whisper and its English model).
set -e
SKIP=$(awk '/^__QUIETFLOW_PAYLOAD__$/ { print NR + 1; exit 0 }' "$0")
for a in "$@"; do
  if [ "$a" = "--extract" ]; then
    tail -n +"$SKIP" "$0" | tar -xzf -
    echo "Unpacked into $(pwd)/@DIR@  (run:  sh @DIR@/install.sh)"
    exit 0
  fi
done
TMP=$(mktemp -d "${TMPDIR:-/tmp}/quietflow-setup.XXXXXX")
chmod 755 "$TMP"
trap 'rm -rf "$TMP"' EXIT INT TERM
echo "Unpacking QuietFlow @VERSION@..."
tail -n +"$SKIP" "$0" | tar -xzf - -C "$TMP"
sh "$TMP/@DIR@/install.sh" "$@"
exit $?
__QUIETFLOW_PAYLOAD__
