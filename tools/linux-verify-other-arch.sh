#!/usr/bin/env bash
# Checks the x64 Linux installers without running them (for an ARM machine that can't run x64):
# program type, linked libraries, newest glibc needed, and each package's metadata and contents.
set -uo pipefail
cd "$(dirname "$0")/.."
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
T=$(mktemp -d)
FAIL=0
ok() { echo "  ok: $*"; }
bad() { echo "  FAILED: $*"; FAIL=1; }

echo "===== .deb (amd64)"
DEB="dist/quietflow_${VER}_amd64.deb"
dpkg-deb -f "$DEB" Architecture Depends
dpkg-deb -x "$DEB" "$T/deb"
file -b "$T/deb/opt/quietflow/quietflow" | grep -q 'x86-64' && ok "program is x86-64" || bad "program type: $(file -b "$T/deb/opt/quietflow/quietflow")"
file -b "$T/deb/opt/quietflow/whisper/bin/whisper-cli" | grep -q 'x86-64' && ok "Whisper is x86-64" || bad "whisper type"
echo "  program links: $(readelf -d "$T/deb/opt/quietflow/quietflow" | grep NEEDED | sed 's/.*\[\(.*\)\]/\1/' | tr '\n' ' ')"
g=$(objdump -T "$T/deb/opt/quietflow/quietflow" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
echo "  program needs glibc $g or newer"
[ -s "$T/deb/opt/quietflow/whisper/models/ggml-base.en.bin" ] && ok "speech model included" || bad "speech model"
[ -f "$T/deb/usr/share/applications/quietflow.desktop" ] && [ -f "$T/deb/etc/xdg/autostart/quietflow.desktop" ] && ok "menu entry and autostart" || bad "desktop files"

echo "===== .rpm (x86_64)"
RPM="dist/quietflow-${VER}-1.x86_64.rpm"
rpm -qp --qf '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' "$RPM" 2>/dev/null | grep -q x86_64 && ok "rpm for x86_64" || bad "rpm arch"
n=$(rpm -qlp "$RPM" 2>/dev/null | wc -l); [ "$n" -gt 20 ] && ok "rpm lists $n files" || bad "rpm file list"

echo "===== Arch package (x86_64)"
PKG="dist/quietflow-${VER}-1-x86_64.pkg.tar.zst"
bsdtar -xOf "$PKG" .PKGINFO | grep -q '^arch = x86_64' && ok "Arch package for x86_64" || bad "pkg arch"
mkdir -p "$T/arch"; bsdtar -xf "$PKG" -C "$T/arch"
cmp -s "$T/arch/opt/quietflow/quietflow" "$T/deb/opt/quietflow/quietflow" && ok "same program as the .deb" || bad "program differs"

echo "===== universal installer (x64)"
RUN="dist/QuietFlow-Setup-${VER}-linux-x64.run"
(cd "$T" && sh "$OLDPWD/$RUN" --extract >/dev/null) && ok "unpacks" || bad "unpack"
grep -q '^ARCH="x86_64"' "$T/quietflow-${VER}-linux-x64/install.sh" && ok "installer checks for x86_64 PCs" || bad "installer arch"
out=$(sh "$RUN" --user --no-launch 2>&1); echo "$out" | grep -q "for x86_64 PCs, but this PC is" && ok "refuses politely on the wrong kind of PC" || bad "wrong-PC check: $out"

rm -rf "$T"
echo
[ $FAIL = 0 ] && echo "X64 LINUX INSTALLERS CHECK OUT" || echo "SOME X64 CHECKS FAILED"
exit $FAIL
