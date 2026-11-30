# Installing QuietFlow

QuietFlow is hold-to-talk dictation that uses your own AI (Claude, ChatGPT, Grok, a free model on
your computer, or any API key).

## Windows 10 and 11 (standalone installers)

Pick the installer for your PC. Each one is complete on its own: nothing else needs to be downloaded
to start dictating.

| Your PC | File |
|---|---|
| Most PCs (Intel or AMD processor) | **QuietFlow-Setup-1.3.0-windows-x64.exe** |
| ARM PCs (Snapdragon, Surface Pro X / Surface Laptop with Snapdragon…) | **QuietFlow-Setup-1.3.0-windows-arm64.exe** |

Not sure? Settings → System → About → "System type" says "x64-based processor" or "ARM-based processor".

1. Run the installer. If SmartScreen says *"Windows protected your PC"*, click **More info → Run
   anyway** (the installer isn't code-signed).
2. Windows asks once for an administrator: QuietFlow installs for everyone on the PC, in
   `C:\Program Files\QuietFlow`. (Choose "Install for me only" instead if you can't be an administrator.)
3. Options:
   - **Start QuietFlow when I sign in** (on by default, recommended).
   - **Create a desktop shortcut**.
   - **Also set up free AI cleanup on this PC**: installs Ollama and downloads a small model (about
     2 GB) in the background after QuietFlow opens. Needs internet.
4. QuietFlow opens. Hold **Win + Shift**, talk, and let go.

What's included: the QuietFlow program, the Whisper speech program for your kind of PC (with its
runtime files), and the English speech model. Speech recognition works offline straight away.

On first start, QuietFlow picks an AI for cleanup that works on that PC: your Claude or ChatGPT plan
if Claude Code or Codex is installed, or a local AI app that's running. If there's none, Home offers
**Set up free local AI** (one click) and Settings has every other option.

**Update:** run a newer installer. It closes QuietFlow, keeps your settings and history, and
removes an older "just for me" copy (version 1.0.x) automatically.
**Uninstall:** Settings → Apps → Installed apps → QuietFlow → Uninstall. Your history stays in
`%APPDATA%\QuietFlow` until you delete that folder.

**Silent install** (for setting up several PCs):

```
QuietFlow-Setup-1.3.0-windows-x64.exe /VERYSILENT /SUPPRESSMSGBOXES /TASKS="startup"
```

Add `/CURRENTUSER` to install without an administrator, just for the signed-in user.

## macOS (11 Big Sur or newer, Apple silicon or Intel)

1. Open **QuietFlow-1.3.0-macos-…dmg** and drag **QuietFlow** into **Applications**.
2. The first time, right-click QuietFlow → **Open** (it isn't signed by Apple yet).
3. Allow the three permissions macOS asks for:
   - **Microphone**: to hear you.
   - **Accessibility** (System Settings → Privacy & Security → Accessibility): to paste for you.
   - **Input Monitoring** (same place): to notice the shortcut.
4. For free on-computer speech recognition, install Whisper once with Homebrew:
   `brew install whisper-cpp`. Then press **Download** in QuietFlow's Settings to get the speech model.
5. On a Mac you talk with **Ctrl + ⌥ Option**.

## Linux (standalone installers, x64 and ARM64)

Like the Windows installers, each one is complete: speech recognition (Whisper with its English
model) is included and works offline. Needs a Linux from about 2021 on (glibc 2.34+). `uname -m` says
`x86_64` (use the x64 / amd64 / x86_64 files) or `aarch64` (ARM64).

| Your Linux | Install |
|---|---|
| **Ubuntu, Debian, Kali, Linux Mint, Pop!_OS, Zorin, elementary, MX** | double-click **quietflow_1.3.0_amd64.deb**, or `sudo apt install ./quietflow_1.3.0_amd64.deb` |
| **Fedora, openSUSE, RHEL / Rocky / Alma 9+** | `sudo dnf install ./quietflow-1.3.0-1.x86_64.rpm` (openSUSE: `sudo zypper install ./…rpm`) |
| **Arch, Manjaro, EndeavourOS, CachyOS** | `sudo pacman -U quietflow-1.3.0-1-x86_64.pkg.tar.zst` |
| **Any other Linux** | `sh QuietFlow-Setup-1.3.0-linux-x64.run` (for everyone; asks for your password) or `--user` (just for you) |

Each adds QuietFlow to the app menu and starts it when you sign in. Hold **Super + Shift** (Super is the
Windows key), talk, and let go.

QuietFlow reads the shortcut and pastes through X11. Kali, Mint and Xfce use X11. On a Wayland
desktop (Ubuntu's and Fedora's default), choose the "Ubuntu on Xorg" (or similar) session at the
login screen for the shortcut and pasting to work.

**Remove:** `sudo apt remove quietflow` / `sudo dnf remove quietflow` / `sudo pacman -R quietflow`, or
`sh /opt/quietflow/uninstall.sh` for the universal installer.

## Local AI (free, private)

QuietFlow finds these when they're running: **Ollama, LM Studio, Jan, llama.cpp server, LocalAI,
GPT4All, KoboldCpp, text-generation-webui, vLLM, Msty**. In Settings → AI cleanup, each one is listed
with its models and a **Use** button. For the easiest start, press **Set up free local AI**: QuietFlow
installs Ollama (Windows) and downloads a small model. In LM Studio, Jan or GPT4All, switch on their
"local server" option first.

## Connecting AI apps (MCP)

In QuietFlow's **Settings → Integrations → Connect your AI apps**, press **Connect** next to Claude
Code, Claude Desktop, ChatGPT/Codex, Cursor or OpenClaw. For a program of your choice, press **Copy
settings** and paste them into its MCP settings. The server is the QuietFlow program itself, started
as `quietflow --mcp`.

## Building it yourself

You need Rust (https://rustup.rs).

| System | Command | Result |
|---|---|---|
| Windows | `tools\windows-installer.cmd all` (needs Inno Setup 6 and the Visual Studio C++ build tools for x64 and ARM64) | `dist\QuietFlow-Setup-…-windows-x64.exe` and `…-arm64.exe` |
| Windows (test) | `tools\test-windows-installer.cmd all` | installs each silently, checks it, uninstalls |
| Linux | `bash tools/linux-installers.sh all` (as root on Debian/Ubuntu, or `tools\linux-installers.cmd all` from Windows with WSL) | `dist/*.deb`, `dist/*.rpm`, `dist/*.pkg.tar.zst`, `dist/*.run` for x64 and ARM64 |
| Linux (test) | `bash tools/linux-test-installers.sh` | installs each one for this PC's kind, checks it, removes it |
| macOS | `bash tools/macos-package.sh` | `dist/QuietFlow-…dmg` |

The GitHub workflow in `.github/workflows/release.yml` builds all of these automatically whenever a
version tag (like `v1.3.0`) is pushed.
