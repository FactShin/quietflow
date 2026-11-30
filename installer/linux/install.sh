#!/bin/sh
# QuietFlow installer for any Linux distribution (Debian, Ubuntu, Kali, Mint, Fedora, Arch, openSUSE…).
# It sits next to the program in the universal installer (.run) and the portable folder.
#
#   sh install.sh               install for everyone on this PC (asks for your password),
#                               or just for you when that isn't possible
#   sh install.sh --user        install just for you (no password)
#   sh install.sh --uninstall   remove QuietFlow (settings and history in ~/.config/QuietFlow are kept)
#   --no-autostart              don't start QuietFlow when you sign in
#   --no-launch                 don't open QuietFlow when the install is done
set -e

HERE=$(cd "$(dirname "$0")" && pwd)
VERSION="@VERSION@"
ARCH="@ARCH@"
MODE=system
UNINSTALL=0
AUTOSTART=1
LAUNCH=1
for a in "$@"; do
  case "$a" in
    --user) MODE=user ;;
    --uninstall) UNINSTALL=1 ;;
    --no-autostart) AUTOSTART=0 ;;
    --no-launch) LAUNCH=0 ;;
    --help|-h) sed -n '2,12p' "$0"; exit 0 ;;
  esac
done

say() { printf '%s\n' "$*"; }

# ---- the right kind of PC?
m=$(uname -m)
[ "$m" = "arm64" ] && m=aarch64
if [ "$UNINSTALL" = 0 ] && [ "$m" != "$ARCH" ]; then
  if [ "$ARCH" = x86_64 ]; then other=arm64; else other=x64; fi
  say "This installer is for $ARCH PCs, but this PC is $m. Use the linux-$other installer instead."
  exit 1
fi

# ---- where things go
paths() {
  if [ "$MODE" = system ]; then
    DEST=/opt/quietflow
    BIN=/usr/local/bin
    APPS=/usr/share/applications
    ICONS=/usr/share/icons/hicolor
    AUTO=/etc/xdg/autostart
  else
    DEST="$HOME/.local/opt/quietflow"
    BIN="$HOME/.local/bin"
    APPS="$HOME/.local/share/applications"
    ICONS="$HOME/.local/share/icons/hicolor"
    AUTO="$HOME/.config/autostart"
  fi
}

refresh_menus() {
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$APPS" 2>/dev/null || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f "$ICONS" 2>/dev/null || true
}

remove_files() {
  rm -rf "$DEST"
  rm -f "$BIN/quietflow" "$APPS/quietflow.desktop" "$AUTO/quietflow.desktop"
  for s in 16 24 32 48 64 128 256 512; do rm -f "$ICONS/${s}x${s}/apps/quietflow.png"; done
  refresh_menus
}

# ---- run as administrator when installing for everyone
need_root() {
  [ "$(id -u)" -eq 0 ] && return 0
  if command -v sudo >/dev/null 2>&1 && [ -t 0 ]; then
    say "QuietFlow installs for everyone on this PC, so your password may be asked."
    sudo sh "$HERE/install.sh" "$@" --no-launch
    return 1
  elif command -v pkexec >/dev/null 2>&1; then
    pkexec sh "$HERE/install.sh" "$@" --no-launch
    return 1
  fi
  return 2
}

# ---- uninstall
if [ "$UNINSTALL" = 1 ]; then
  if [ -d /opt/quietflow ] && [ "$MODE" = system ]; then
    paths
    if [ "$(id -u)" -ne 0 ]; then
      if command -v sudo >/dev/null 2>&1 && [ -t 0 ]; then exec sudo sh "$0" "$@"; fi
      if command -v pkexec >/dev/null 2>&1; then exec pkexec sh "$0" "$@"; fi
      say "Removing QuietFlow for everyone needs an administrator: run this with sudo."; exit 1
    fi
  else
    MODE=user; paths
  fi
  pkill -x quietflow 2>/dev/null || true
  remove_files
  say "QuietFlow is removed. Your settings and history are still in ~/.config/QuietFlow (delete that folder to remove them too)."
  exit 0
fi

# ---- already installed by the package manager?
pkg_installed() {
  # dpkg remembers removed packages ("config-files"): only "install ok installed" counts.
  dpkg-query -W -f='${Status}' quietflow 2>/dev/null | grep -q 'install ok installed' && return 0
  rpm -q quietflow >/dev/null 2>&1 && return 0
  pacman -Q quietflow >/dev/null 2>&1 && return 0
  return 1
}
if [ "$MODE" = system ] && pkg_installed; then
  say "QuietFlow is already installed through your package manager (.deb, .rpm or Arch package)."
  say "Remove it there first, or update it with the newer package of the same kind."
  exit 1
fi

if [ "$MODE" = system ] && [ "$(id -u)" -ne 0 ]; then
  set +e
  need_root "$@"
  r=$?
  set -e
  if [ $r = 1 ]; then
    # The administrator part ran in a child; open QuietFlow now as you (not as administrator).
    if [ -x /opt/quietflow/quietflow ]; then
      if [ "$LAUNCH" = 1 ] && [ -n "$DISPLAY$WAYLAND_DISPLAY" ]; then
        nohup /opt/quietflow/quietflow >/dev/null 2>&1 &
      fi
      exit 0
    fi
    say "The install for everyone didn't finish. To install just for you instead, run:  sh $0 --user"
    exit 1
  fi
  say "No administrator access here, so QuietFlow is installed just for you."
  MODE=user
fi
paths

# ---- install
say "Installing QuietFlow $VERSION into $DEST…"
pkill -x quietflow 2>/dev/null || true
rm -rf "$DEST"
mkdir -p "$DEST" "$BIN" "$APPS"
cp -R "$HERE/quietflow" "$HERE/whisper" "$HERE/install.sh" "$DEST/"
[ -f "$HERE/README.txt" ] && cp "$HERE/README.txt" "$DEST/"
# QuietFlow's license, and the notices and license texts of the software it is built from.
for f in LICENSE.md THIRD_PARTY_NOTICES.md; do
  if [ -f "$HERE/$f" ]; then cp "$HERE/$f" "$DEST/"; fi
done
chmod 755 "$DEST/quietflow" "$DEST"/whisper/bin/* "$DEST/install.sh"
if [ "$MODE" = user ]; then flag=" --user"; else flag=""; fi
cat > "$DEST/uninstall.sh" <<EOF
#!/bin/sh
# Removes QuietFlow (installed with the universal installer).
exec sh "$DEST/install.sh" --uninstall$flag
EOF
chmod 755 "$DEST/uninstall.sh"
ln -sf "$DEST/quietflow" "$BIN/quietflow"

sed "s|^Exec=.*|Exec=$DEST/quietflow|" "$HERE/quietflow.desktop" > "$APPS/quietflow.desktop"
chmod 644 "$APPS/quietflow.desktop"
for png in "$HERE"/icons/*x*.png; do
  s=$(basename "$png" .png)
  mkdir -p "$ICONS/$s/apps"
  cp "$png" "$ICONS/$s/apps/quietflow.png"
done
if [ "$AUTOSTART" = 1 ]; then
  mkdir -p "$AUTO"
  { sed "s|^Exec=.*|Exec=$DEST/quietflow|" "$HERE/quietflow.desktop"; echo "X-GNOME-Autostart-enabled=true"; echo "X-GNOME-Autostart-Delay=5"; } > "$AUTO/quietflow.desktop"
fi
refresh_menus

# ---- anything missing on this system?
LDC=$(command -v ldconfig || echo /sbin/ldconfig)
missing=""
for lib in libasound.so.2 libX11.so.6 libxkbcommon-x11.so.0 libEGL.so.1 libstdc++.so.6 libgomp.so.1; do
  "$LDC" -p 2>/dev/null | grep -q "$lib" || missing="$missing $lib"
done
say ""
say "QuietFlow $VERSION is installed."
if [ -n "$missing" ]; then
  say "Some system libraries it uses weren't found:$missing"
  say "  Debian/Ubuntu/Kali/Mint: sudo apt install libasound2t64 libx11-6 libxkbcommon-x11-0 libegl1 libgomp1   (libasound2 on older ones)"
  say "  Fedora:                  sudo dnf install alsa-lib libX11 libxkbcommon-x11 mesa-libEGL libgomp"
  say "  Arch/Manjaro:            sudo pacman -S alsa-lib libx11 libxkbcommon-x11 libglvnd gcc-libs"
  say "  openSUSE:                sudo zypper install libasound2 libX11-6 libxkbcommon-x11-0 libEGL1 libgomp1"
fi
if [ "$MODE" = user ]; then
  case ":$PATH:" in *":$BIN:"*) ;; *) say "(To run it from a terminal, add $BIN to your PATH.)" ;; esac
fi
say "Open QuietFlow from your app menu, then hold Super + Shift (Super is the Windows key) and talk."
if [ "${XDG_SESSION_TYPE:-}" = wayland ]; then
  say "Note: you're in a Wayland session. For the shortcut and pasting to work, choose an Xorg/X11"
  say "session at the login screen (QuietFlow's window works either way)."
fi
say "To remove it later:  sh $DEST/uninstall.sh"
if [ "$LAUNCH" = 1 ] && [ "$(id -u)" -ne 0 ] && [ -n "$DISPLAY$WAYLAND_DISPLAY" ]; then
  nohup "$DEST/quietflow" >/dev/null 2>&1 &
fi
exit 0
