#!/usr/bin/env bash
# Tests the Linux installers for this machine's kind of PC (run as root on Debian/Ubuntu, e.g. WSL):
#   .deb   apt install → files, menu entry, icon, autostart → program answers → offline speech
#          from the bundled Whisper (empty data folder; the test recording must come back with
#          the words "Tuesday" and "door") → apt remove leaves nothing
#   .run   universal installer, for everyone and "just for me" → same checks → its uninstaller
#   .rpm   metadata and dependencies → installed into a scratch root → program answers
#   .pkg.tar.zst   metadata (.PKGINFO, .MTREE) → unpacked → program answers
set -uo pipefail
cd "$(dirname "$0")/.."
APP=$(pwd)
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
case "$(uname -m)" in x86_64) da=amd64; ra=x86_64; short=x64 ;; aarch64) da=arm64; ra=aarch64; short=arm64 ;; esac
FAIL=0
ok() { echo "  ok: $*"; }
bad() { echo "  FAILED: $*"; FAIL=1; }
check_program() { # $1 = program path
  "$1" --mcp < tools/mcp-test.jsonl 2>/dev/null | grep -q serverInfo && ok "program starts and answers" || bad "program did not answer"
  rm -rf /tmp/qf-test-data
  local t
  t=$(QUIETFLOW_DATA=/tmp/qf-test-data/data.json "$1" --transcribe tools/test-speech.wav 2>&1)
  if [ $? -eq 0 ] && echo "$t" | grep -qi 'tuesday' && echo "$t" | grep -qi 'door'; then ok "offline speech from the bundled Whisper: \"$t\""; else bad "bundled speech recognition: $t"; fi
  [ -d /tmp/qf-test-data/whisper ] && echo "  note: something was downloaded"
  rm -rf /tmp/qf-test-data
}

echo "===== .deb ($da)"
DEB="dist/quietflow_${VER}_${da}.deb"
dpkg-deb -f "$DEB" Package Version Architecture Depends
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "./$DEB" >/dev/null 2>&1 && ok "installed with apt" || bad "apt install"
[ -x /opt/quietflow/quietflow ] && [ -L /usr/bin/quietflow ] && ok "program in /opt/quietflow, command 'quietflow'" || bad "program files"
[ -x /opt/quietflow/whisper/bin/whisper-cli ] && [ -s /opt/quietflow/whisper/models/ggml-base.en.bin ] && ok "Whisper and speech model included" || bad "Whisper files"
[ -f /usr/share/applications/quietflow.desktop ] && [ -f /usr/share/icons/hicolor/256x256/apps/quietflow.png ] && ok "app menu entry and icon" || bad "menu entry/icon"
[ -f /etc/xdg/autostart/quietflow.desktop ] && ok "starts when you sign in" || bad "autostart entry"
echo "  libraries the program links: $(readelf -d /opt/quietflow/quietflow | grep NEEDED | sed 's/.*\[\(.*\)\]/\1/' | tr '\n' ' ')"
check_program /usr/bin/quietflow
DEBIAN_FRONTEND=noninteractive apt-get remove -y -qq quietflow >/dev/null 2>&1
[ ! -e /opt/quietflow ] && [ ! -e /usr/bin/quietflow ] && [ ! -e /usr/share/applications/quietflow.desktop ] \
  && [ ! -e /etc/xdg/autostart/quietflow.desktop ] && ok "removed cleanly (program, menu entry, autostart)" || bad "files left after removal"
# Left "removed" (not purged) on purpose: the universal installer must still work afterwards.

echo "===== universal installer (.run, $short)"
RUN="dist/QuietFlow-Setup-${VER}-linux-${short}.run"
sh "$RUN" --no-launch >/tmp/qf-run.log 2>&1 && ok "installed for everyone" || { bad "install"; cat /tmp/qf-run.log; }
[ -x /opt/quietflow/quietflow ] && [ -L /usr/local/bin/quietflow ] && [ -f /usr/share/applications/quietflow.desktop ] && ok "program, command and menu entry" || bad "files"
grep -q '^Exec=/opt/quietflow/quietflow' /usr/share/applications/quietflow.desktop && ok "menu entry points at the program" || bad "menu entry Exec"
check_program /usr/local/bin/quietflow
sh /opt/quietflow/uninstall.sh >/dev/null 2>&1
[ ! -e /opt/quietflow ] && [ ! -e /usr/local/bin/quietflow ] && ok "its uninstaller removed everything" || bad "uninstall left files"
export QFHOME=/tmp/qf-home
rm -rf "$QFHOME"; mkdir -p "$QFHOME"
HOME="$QFHOME" sh "$RUN" --user --no-launch >/tmp/qf-run.log 2>&1 && ok "installed just for one user" || { bad "--user install"; cat /tmp/qf-run.log; }
[ -x "$QFHOME/.local/opt/quietflow/quietflow" ] && [ -f "$QFHOME/.local/share/applications/quietflow.desktop" ] && [ -f "$QFHOME/.config/autostart/quietflow.desktop" ] && ok "user install files" || bad "user install files"
HOME="$QFHOME" sh "$QFHOME/.local/opt/quietflow/uninstall.sh" >/dev/null 2>&1
[ ! -e "$QFHOME/.local/opt/quietflow" ] && ok "user uninstall" || bad "user uninstall left files"
rm -rf "$QFHOME"
sh "$RUN" --help | head -3 >/dev/null && ok "--help works"

echo "===== .rpm ($ra)"
RPM="dist/quietflow-${VER}-1.${ra}.rpm"
rpm -qp --qf '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' "$RPM" 2>/dev/null && ok "readable rpm" || bad "rpm metadata"
rpm -qp --requires "$RPM" 2>/dev/null | grep -v '^rpmlib' | tr '\n' ' '; echo
R=/tmp/qf-rpmroot
rm -rf "$R"; mkdir -p "$R"
rpm --root "$R" --dbpath /var/lib/rpm --initdb 2>/dev/null
rpm -i --root "$R" --dbpath /var/lib/rpm --nodeps --noscripts "$RPM" 2>/dev/null && ok "installs (scratch root)" || bad "rpm install"
[ -x "$R/opt/quietflow/quietflow" ] && [ -s "$R/opt/quietflow/whisper/models/ggml-base.en.bin" ] && ok "files in place" || bad "rpm files"
"$R/opt/quietflow/quietflow" --mcp < tools/mcp-test.jsonl 2>/dev/null | grep -q serverInfo && ok "program from the rpm answers" || bad "rpm program"
rm -rf "$R"

echo "===== Arch package ($ra)"
PKG="dist/quietflow-${VER}-1-${ra}.pkg.tar.zst"
bsdtar -xOf "$PKG" .PKGINFO | grep -E '^(pkgname|pkgver|arch|depend) ' | tr '\n' ' '; echo
bsdtar -tf "$PKG" | head -2 | tr '\n' ' '; echo
bsdtar -tf "$PKG" | grep -q '^.MTREE$' && ok ".PKGINFO and .MTREE present" || bad "package metadata"
A=/tmp/qf-archroot
rm -rf "$A"; mkdir -p "$A"
bsdtar -xf "$PKG" -C "$A" && [ -x "$A/opt/quietflow/quietflow" ] && ok "unpacks" || bad "unpack"
"$A/opt/quietflow/quietflow" --mcp < tools/mcp-test.jsonl 2>/dev/null | grep -q serverInfo && ok "program from the Arch package answers" || bad "arch program"
rm -rf "$A"

echo
[ $FAIL = 0 ] && echo "ALL LINUX INSTALLER TESTS PASSED" || echo "SOME LINUX INSTALLER TESTS FAILED"
exit $FAIL
