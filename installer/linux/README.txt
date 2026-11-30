QuietFlow for Linux
===================

Install:     sh install.sh            (for everyone on this PC; asks for your password)
             sh install.sh --user     (just for you, no password)
Remove:      sh /opt/quietflow/uninstall.sh   (or ~/.local/opt/quietflow/uninstall.sh)

Then open QuietFlow from your app menu, hold Super + Shift (Super is the Windows key), talk, and let go.

Speech recognition (Whisper with its English model) is included and works offline.
AI cleanup: Settings lists every option. "Set up free local AI" installs Ollama for you.

Works on X11 desktops (Kali, Mint Cinnamon/MATE/Xfce, Xfce, KDE on X11, …). On a Wayland
session (Ubuntu's and Fedora's default) the window works, but for the shortcut and pasting choose
the "Xorg"/"X11" session at the login screen.
