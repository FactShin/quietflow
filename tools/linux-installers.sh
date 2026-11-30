#!/usr/bin/env bash
# Builds QuietFlow's Linux installers, for 64-bit Intel/AMD (x64) and 64-bit ARM (arm64) PCs:
#
#   dist/quietflow_<ver>_amd64.deb / _arm64.deb             Debian, Ubuntu, Kali, Linux Mint, Pop!_OS, Zorin,
#                                                            elementary OS, MX Linux, Raspberry Pi OS (arm64)…
#   dist/quietflow-<ver>-1.x86_64.rpm / .aarch64.rpm         Fedora, openSUSE, RHEL / Rocky / AlmaLinux 9+, Nobara…
#   dist/quietflow-<ver>-1-x86_64.pkg.tar.zst / -aarch64     Arch, Manjaro, EndeavourOS, Garuda, CachyOS…
#   dist/QuietFlow-Setup-<ver>-linux-x64.run / -arm64.run    any distribution (universal installer)
#
# Like the Windows installers, each one is standalone: the program, the Whisper speech program
# and the English speech model are inside, so speech recognition works offline right away.
#
# The program is built with cargo-zigbuild against glibc 2.31 and links only libasound (sound)
# besides glibc, so one build runs on every distribution from about 2020 on. The bundled Whisper
# program comes from whisper.cpp's Ubuntu release build.
#
# Run as root (or with sudo) on Debian/Ubuntu (it installs its build tools once), e.g. in WSL:
#   wsl -d Ubuntu-24.04 -u root -- bash /mnt/c/quietflow/app/tools/linux-installers.sh [x64|arm64|all]
set -euo pipefail
cd "$(dirname "$0")/.."
APP=$(pwd)
WHICH=${1:-all}
export DEBIAN_FRONTEND=noninteractive
SUDO=""
[ "$(id -u)" -ne 0 ] && SUDO="sudo"
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
OUT="$APP/dist"
mkdir -p "$OUT"
say() { printf '\n== %s\n' "$*"; }

# Never fill the disk: each kind of PC needs about 0.6 GB for its four installers plus room to
# build (WSL's own disk lives on the same Windows drive).
need_space() {
  local free_mb
  free_mb=$(df -Pm "$OUT" | awk 'NR==2 {print $4}')
  if [ "${free_mb:-0}" -lt "$1" ]; then
    echo "Stopping: only ${free_mb} MB free on the drive holding $OUT (need about $1 MB). Free some space and run again."
    exit 3
  fi
}
need_space 1500

# ------------------------------------------------------------------ build tools (once)
need_pkgs=(build-essential pkg-config curl ca-certificates xz-utils zstd rpm libarchive-tools file binutils)
missing=()
for p in "${need_pkgs[@]}"; do dpkg -s "$p" >/dev/null 2>&1 || missing+=("$p"); done
if [ ${#missing[@]} -gt 0 ]; then
  say "Installing build tools: ${missing[*]}"
  $SUDO apt-get update -qq
  $SUDO apt-get install -y -qq "${missing[@]}" >/dev/null
fi
if ! command -v cargo >/dev/null 2>&1; then
  [ -x "$HOME/.cargo/bin/cargo" ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi
rustup target add x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu >/dev/null 2>&1
ZIG_VER=0.13.0
HOST=$(uname -m)
ZDIR="$HOME/.local/zig-$ZIG_VER"
if [ ! -x "$ZDIR/zig" ]; then
  say "Getting zig $ZIG_VER (used to build for older glibc and for the other kind of PC)"
  mkdir -p "$ZDIR"
  curl -fsSL "https://ziglang.org/download/$ZIG_VER/zig-linux-$HOST-$ZIG_VER.tar.xz" | tar -xJ -C "$ZDIR" --strip-components=1
fi
export PATH="$ZDIR:$HOME/.cargo/bin:$PATH"
command -v cargo-zigbuild >/dev/null 2>&1 || { say "Building cargo-zigbuild (once)"; cargo install cargo-zigbuild --locked -q; }

# ------------------------------------------------------------------ libasound to link against
# Only the shared library is needed at build time; each user's own system provides it at run time.
SYS="$HOME/quietflow-sysroot"
asound_sysroot() {
  local da=$1 multi=$2 d="$SYS/$1"
  [ -e "$d/lib/libasound.so" ] && return 0
  mkdir -p "$d/lib" "$d/pkgconfig" "$d/x"
  local pool=https://deb.debian.org/debian/pool/main/a/alsa-lib
  local f
  f=$(curl -fsSL "$pool/" | grep -o "libasound2_[^\"<>]*_${da}\.deb" | sort -uV | tail -1)
  [ -n "$f" ] || { echo "No libasound2 package for $da found at $pool"; exit 1; }
  curl -fsSL -o "$d/$f" "$pool/$f"
  dpkg-deb -x "$d/$f" "$d/x"
  cp -a "$d/x/usr/lib/$multi/"libasound.so.2* "$d/lib/"
  ln -sf libasound.so.2 "$d/lib/libasound.so"
  cat > "$d/pkgconfig/alsa.pc" <<EOF
libdir=$d/lib
Name: alsa
Description: ALSA library (for linking only)
Version: 1.2
Libs: -L\${libdir} -lasound
Cflags:
EOF
}

# ------------------------------------------------------------------ Whisper (bundled speech)
PAY="$APP/installer/linux/payload"
mkdir -p "$PAY/models"
MODEL="$PAY/models/ggml-base.en.bin"
if [ ! -s "$MODEL" ]; then
  if [ -s "$APP/installer/windows/payload/models/ggml-base.en.bin" ]; then
    cp "$APP/installer/windows/payload/models/ggml-base.en.bin" "$MODEL"
  else
    say "Downloading the English speech model"
    curl -fL -o "$MODEL.part" https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin
    mv "$MODEL.part" "$MODEL"
  fi
fi
whisper_payload() {
  local short=$1 asset="whisper-bin-ubuntu-$1.tar.gz" bin="$PAY/$1/whisper/bin"
  [ -x "$bin/whisper-cli" ] && [ -x "$bin/whisper-server" ] && return 0
  say "Getting the Whisper program for $short"
  local url auth=()
  # On GitHub's build machines, use the workflow's token so the shared address isn't rate-limited.
  [ -n "${GITHUB_TOKEN:-}" ] && auth=(-H "Authorization: Bearer $GITHUB_TOKEN")
  url=$(curl -fsSL -H 'User-Agent: QuietFlow-build' "${auth[@]}" 'https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=15' \
        | grep -o "https://[^\"]*/$asset" | head -1)
  [ -n "$url" ] || { echo "No $asset in recent whisper.cpp releases"; exit 1; }
  local tmp
  tmp=$(mktemp -d)
  curl -fsSL -o "$tmp/w.tgz" "$url"
  tar -xzf "$tmp/w.tgz" -C "$tmp"
  mkdir -p "$bin"
  cp "$(find "$tmp" -type f -name whisper-cli | head -1)" "$bin/"
  # The server keeps the model loaded between dictations (optional: QuietFlow falls back to the cli).
  srv=$(find "$tmp" -type f -name whisper-server | head -1)
  [ -n "$srv" ] && cp "$srv" "$bin/"
  # The shared libraries it uses, flattened next to it (QuietFlow sets LD_LIBRARY_PATH to this folder).
  find "$tmp" \( -type f -o -type l \) -name '*.so*' -exec cp -a {} "$bin/" \;
  chmod 755 "$bin"/*
  echo "whisper.cpp $(basename "$(dirname "$url")") ($asset), MIT licence (full text in THIRD_PARTY_NOTICES.md): https://github.com/ggml-org/whisper.cpp" > "$bin/SOURCE.txt"
  rm -rf "$tmp"
}

# ------------------------------------------------------------------ one kind of PC
DESKTOP="[Desktop Entry]
Type=Application
Name=QuietFlow
GenericName=Voice dictation
Comment=Hold-to-talk dictation with the speech and AI services you choose.
Exec=/opt/quietflow/quietflow
Icon=quietflow
Terminal=false
Categories=Utility;Accessibility;
Keywords=dictation;voice;speech;whisper;transcribe;"
ICON_SIZES="16 24 32 48 64 128 256 512"

build_one() {
  local short=$1 triple da ra multi
  if [ "$short" = x64 ]; then triple=x86_64-unknown-linux-gnu; da=amd64; ra=x86_64; multi=x86_64-linux-gnu
  else triple=aarch64-unknown-linux-gnu; da=arm64; ra=aarch64; multi=aarch64-linux-gnu; fi

  need_space 1200
  asound_sysroot "$da" "$multi"
  whisper_payload "$short"

  say "Building QuietFlow $VER for $short ($triple, glibc 2.31)"
  export CARGO_TARGET_DIR="$HOME/quietflow-target-dist"
  PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR="$SYS/$da/pkgconfig" PKG_CONFIG_PATH="" \
    cargo zigbuild --release --target "$triple.2.31" -q
  local BIN="$CARGO_TARGET_DIR/$triple/release/quietflow"
  file -b "$BIN" | cut -c1-90
  local need_glibc
  need_glibc=$( { objdump -T "$BIN"; for f in "$PAY/$short/whisper/bin/"*; do objdump -T "$f" 2>/dev/null; done; } \
                | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
  echo "needs glibc $need_glibc or newer (program and Whisper together)"

  local WORK
  WORK=$(mktemp -d)
  # ---- the installed tree, shared by .deb, .rpm and the Arch package
  local S="$WORK/stage"
  mkdir -p "$S/opt/quietflow/whisper/models" "$S/usr/bin" "$S/usr/share/applications" \
           "$S/usr/share/doc/quietflow" "$S/etc/xdg/autostart"
  install -m 755 "$BIN" "$S/opt/quietflow/quietflow"
  cp -a "$PAY/$short/whisper/bin" "$S/opt/quietflow/whisper/"
  cp "$MODEL" "$S/opt/quietflow/whisper/models/"
  ln -s /opt/quietflow/quietflow "$S/usr/bin/quietflow"
  echo "$DESKTOP" > "$S/usr/share/applications/quietflow.desktop"
  { echo "$DESKTOP"; echo "X-GNOME-Autostart-enabled=true"; echo "X-GNOME-Autostart-Delay=5"; } > "$S/etc/xdg/autostart/quietflow.desktop"
  for s in $ICON_SIZES; do
    install -D -m 644 "assets/icons/${s}x${s}.png" "$S/usr/share/icons/hicolor/${s}x${s}/apps/quietflow.png"
  done
  cp INSTALL.md README.md "$S/usr/share/doc/quietflow/"
  # QuietFlow's own license, and the notices and license texts of the software it is built from.
  install -m 644 LICENSE.md THIRD_PARTY_NOTICES.md "$S/usr/share/doc/quietflow/"
  cp "$PAY/$short/whisper/bin/SOURCE.txt" "$S/usr/share/doc/quietflow/WHISPER.txt"
  find "$S" -type d -exec chmod 755 {} +
  local SIZE_K
  SIZE_K=$(du -sk "$S" | cut -f1)

  # ---- .deb
  say "Making the .deb ($da)"
  local D="$WORK/deb"
  cp -al "$S" "$D"   # hard links: no second copy of the speech model
  mkdir -p "$D/DEBIAN"
  cat > "$D/DEBIAN/control" <<EOF
Package: quietflow
Version: ${VER}
Architecture: ${da}
Maintainer: QuietFlow <noreply@quietflow.invalid>
Installed-Size: ${SIZE_K}
Depends: libc6 (>= ${need_glibc}), libasound2t64 | libasound2, libx11-6, libx11-xcb1, libxcursor1, libxrandr2, libxi6, libxkbcommon-x11-0, libegl1 | libgl1, libstdc++6, libgomp1
Recommends: xdg-utils, curl
Section: utils
Priority: optional
Description: Hold-to-talk dictation with the speech and AI services you choose
 Hold a shortcut, speak, let go: QuietFlow types what you said into any app,
 cleaned up by Claude, ChatGPT, Grok, a free AI on your computer (Ollama,
 LM Studio…) or any API key. Speech recognition (Whisper) runs offline and is
 included.
EOF
  cat > "$D/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
exit 0
EOF
  cp "$D/DEBIAN/postinst" "$D/DEBIAN/postrm"
  chmod 755 "$D/DEBIAN/postinst" "$D/DEBIAN/postrm"
  rm -f "$OUT/quietflow_${VER}_${da}.deb"
  dpkg-deb --build --root-owner-group -Zxz "$D" "$OUT/quietflow_${VER}_${da}.deb" >/dev/null

  # ---- .rpm
  say "Making the .rpm ($ra)"
  local R="$WORK/rpm"
  mkdir -p "$R/SPECS" "$R/BUILD" "$R/RPMS"
  cat > "$R/SPECS/quietflow.spec" <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%define __strip /bin/true
Name: quietflow
Version: ${VER}
Release: 1
Summary: Hold-to-talk dictation with the speech and AI services you choose
License: PolyForm-Noncommercial-1.0.0
URL: https://github.com/
AutoReqProv: no
Requires: libasound.so.2()(64bit), libX11.so.6()(64bit), libxkbcommon-x11.so.0()(64bit), libEGL.so.1()(64bit), libstdc++.so.6()(64bit), libgomp.so.1()(64bit)

%description
Hold a shortcut, speak, let go: QuietFlow types what you said into any app, cleaned up by
Claude, ChatGPT, Grok, a free AI on your computer or any API key. Speech recognition
(Whisper) runs offline and is included.

%install
mkdir -p %{buildroot}
cp -a ${S}/. %{buildroot}/

%post
update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || :
gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || :

%postun
update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || :

%files
/opt/quietflow
/usr/bin/quietflow
/usr/share/applications/quietflow.desktop
/usr/share/icons/hicolor/*/apps/quietflow.png
/usr/share/doc/quietflow
%config(noreplace) /etc/xdg/autostart/quietflow.desktop
EOF
  rpmbuild -bb --quiet --target "$ra" \
    --define "_topdir $R" --define "_rpmdir $R/RPMS" \
    --define "_binary_payload w6.xzdio" --define "_buildhost quietflow" \
    "$R/SPECS/quietflow.spec" >/dev/null
  rm -f "$OUT/quietflow-${VER}-1.${ra}.rpm"
  cp "$R/RPMS/$ra/quietflow-${VER}-1.${ra}.rpm" "$OUT/"

  # ---- Arch package (.pkg.tar.zst)
  say "Making the Arch package ($ra)"
  local A="$WORK/arch"
  cp -al "$S" "$A"
  cat > "$A/.PKGINFO" <<EOF
pkgname = quietflow
pkgbase = quietflow
pkgver = ${VER}-1
pkgdesc = Hold-to-talk dictation with the speech and AI services you choose (offline Whisper included)
url = https://github.com/
builddate = $(date +%s)
packager = QuietFlow <noreply@quietflow.invalid>
size = $(du -sb "$S" | cut -f1)
arch = ${ra}
license = custom:PolyForm-Noncommercial-1.0.0
backup = etc/xdg/autostart/quietflow.desktop
depend = glibc
depend = gcc-libs
depend = alsa-lib
depend = libx11
depend = libxcursor
depend = libxrandr
depend = libxi
depend = libxkbcommon-x11
depend = libglvnd
optdepend = ollama: free AI cleanup on this PC
EOF
  (
    cd "$A"
    LANG=C bsdtar --uid 0 --gid 0 -czf .MTREE --format=mtree \
      --options='!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' .PKGINFO opt usr etc
    LANG=C bsdtar --uid 0 --gid 0 -cf - .MTREE .PKGINFO opt usr etc | zstd -q -T0 -19 -c > "$OUT/quietflow-${VER}-1-${ra}.pkg.tar.zst"
  )

  # ---- universal installer (.run) for any distribution
  say "Making the universal installer ($short)"
  local DIR="quietflow-${VER}-linux-${short}"
  local U="$WORK/run/$DIR"
  mkdir -p "$U/icons"
  install -m 755 "$BIN" "$U/quietflow"
  mkdir -p "$U/whisper"
  cp -al "$S/opt/quietflow/whisper/bin" "$S/opt/quietflow/whisper/models" "$U/whisper/"
  for s in $ICON_SIZES; do cp "assets/icons/${s}x${s}.png" "$U/icons/${s}x${s}.png"; done
  echo "$DESKTOP" > "$U/quietflow.desktop"
  sed -e "s/@VERSION@/$VER/g" -e "s/@ARCH@/$ra/g" installer/linux/install.sh > "$U/install.sh"
  cp installer/linux/README.txt "$U/README.txt"
  install -m 644 LICENSE.md THIRD_PARTY_NOTICES.md "$U/"   # install.sh puts them in the install folder
  chmod 755 "$U/install.sh"
  local RUN="$OUT/QuietFlow-Setup-${VER}-linux-${short}.run"
  sed -e "s/@VERSION@/$VER/g" -e "s/@ARCH@/$ra/g" -e "s/@DIR@/$DIR/g" \
      -e "s/@FILE@/QuietFlow-Setup-${VER}-linux-${short}.run/g" installer/linux/run-header.sh > "$RUN"
  tar -C "$WORK/run" --owner=0 --group=0 -czf - "$DIR" >> "$RUN"
  chmod 755 "$RUN"

  rm -rf "$WORK"
}

case "$WHICH" in
  all) build_one x64; build_one arm64 ;;
  x64|arm64) build_one "$WHICH" ;;
  *) echo "usage: $0 [x64|arm64|all]"; exit 1 ;;
esac

say "Linux installers in dist/"
ls -l "$OUT" | grep -E "${VER}.*(\.deb|\.rpm|\.pkg\.tar\.zst|linux-.*\.run)$"
