<p align="center">
  <img src="assets/readme/hero.svg" width="100%" alt="QuietFlow: hold a key, talk, let go. Your words are typed into whatever app you're using, tidied up by the AI you choose.">
</p>

<p align="center">
  <a href="#download"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-download-dark.svg"><img src="assets/readme/nav-download-light.svg" height="34" alt="Download"></picture></a>
  <a href="#highlights"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-new-dark.svg"><img src="assets/readme/nav-new-light.svg" height="34" alt="Highlights"></picture></a>
  <a href="#tour"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-tour-dark.svg"><img src="assets/readme/nav-tour-light.svg" height="34" alt="Tour"></picture></a>
  <a href="#features"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-features-dark.svg"><img src="assets/readme/nav-features-light.svg" height="34" alt="Features"></picture></a>
  <a href="#ai-choices"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-ai-dark.svg"><img src="assets/readme/nav-ai-light.svg" height="34" alt="AI choices"></picture></a>
  <a href="#shortcuts"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-shortcuts-dark.svg"><img src="assets/readme/nav-shortcuts-light.svg" height="34" alt="Shortcuts"></picture></a>
  <a href="#privacy"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-privacy-dark.svg"><img src="assets/readme/nav-privacy-light.svg" height="34" alt="Privacy"></picture></a>
  <a href="#build-it-yourself"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/nav-build-dark.svg"><img src="assets/readme/nav-build-light.svg" height="34" alt="Build it yourself"></picture></a>
</p>

<p align="center">
  <img src="assets/readme/stats.svg" width="100%" alt="24 AI services for cleanup · 10 speech engines · 17 Whisper models · 19 tools for AI apps over MCP · 0 accounts, ads or telemetry · Windows, macOS and Linux">
</p>

## Download

Every installer is **standalone**: the program, the Whisper speech program and the English speech
model are inside, so you can dictate offline the moment it's installed.

<div align="center">

[![Download for Windows: x64, most PCs](assets/readme/btn-windows-x64.svg)](../../releases/download/v1.4.0/QuietFlow-Setup-1.4.0-windows-x64.exe)
[![Windows on ARM: ARM64, Snapdragon and Surface Pro](assets/readme/btn-windows-arm64.svg)](../../releases/download/v1.4.0/QuietFlow-Setup-1.4.0-windows-arm64.exe)

[![Download for Mac: Apple silicon](assets/readme/btn-macos-arm64.svg)](../../releases/download/v1.4.0/QuietFlow-1.4.0-macos-arm64.dmg)
[![Mac with Intel](assets/readme/btn-macos-intel.svg)](../../releases/download/v1.4.0/QuietFlow-1.4.0-macos-x86_64.dmg)

[![Download for Linux: .deb, .rpm, Arch and a universal installer](assets/readme/btn-linux.svg)](#linux)
[![Every download, with SHA256 checksums](assets/readme/btn-all.svg)](../../releases/latest)

</div>

<details>
<summary><b>Which one do I need?</b></summary>
<br>

| Your computer | File |
|---|---|
| Windows 10 (1809+) or 11, most PCs (Intel or AMD) | `QuietFlow-Setup-1.4.0-windows-x64.exe` |
| Windows 11 on ARM (Snapdragon, Surface Pro X…) | `QuietFlow-Setup-1.4.0-windows-arm64.exe` |
| Mac with Apple silicon (M1 and newer) | `QuietFlow-1.4.0-macos-arm64.dmg` |
| Mac with an Intel chip | `QuietFlow-1.4.0-macos-x86_64.dmg` |
| Ubuntu, Debian, Kali, Mint, Pop!_OS, Zorin, elementary, MX | `quietflow_1.4.0_amd64.deb` (ARM: `_arm64.deb`) |
| Fedora, openSUSE, RHEL / Rocky / Alma 9+ | `quietflow-1.4.0-1.x86_64.rpm` (ARM: `.aarch64.rpm`) |
| Arch, Manjaro, EndeavourOS, CachyOS | `quietflow-1.4.0-1-x86_64.pkg.tar.zst` (ARM: `-aarch64`) |
| Any other Linux | `QuietFlow-Setup-1.4.0-linux-x64.run` (ARM: `-linux-arm64.run`) |

**Not sure?** On Windows: Settings → System → About → *System type*. On a Mac: Apple menu → About This
Mac (*Chip*). On Linux: `uname -m` prints `x86_64` (x64) or `aarch64` (ARM64).

Each release also has `SHA256SUMS.txt`, the checksums QuietFlow's own updater checks downloads against.

</details>

<details>
<summary><b>Install on Windows</b></summary>
<br>

1. Run the **QuietFlow-Setup** file you downloaded.
2. If SmartScreen says *"Windows protected your PC"*, click **More info → Run anyway**. The installer
   isn't code-signed yet, so Windows doesn't recognise it.
3. Windows asks once for an administrator: QuietFlow installs for everyone on the PC (or pick *only
   for me*). Optional ticks:
   - **Start QuietFlow when I sign in** (on by default)
   - **Create a desktop shortcut**
   - **Also set up free AI cleanup on this PC**: installs Ollama and a small model (about 2 GB) in
     the background
4. QuietFlow opens with a short first-start guide. Hold <kbd>Win</kbd> + <kbd>Shift</kbd>, talk, and let go.

**Several PCs:** `QuietFlow-Setup-1.4.0-windows-x64.exe /VERYSILENT /SUPPRESSMSGBOXES /TASKS="startup"`
(add `/CURRENTUSER` to install without an administrator).
**Update:** run a newer installer. It closes the running copy and keeps your settings and history.
**Uninstall:** Settings → Apps → Installed apps → QuietFlow. Your data stays in `%APPDATA%\QuietFlow`
until you delete that folder.

</details>

<details>
<summary><b>Install on a Mac</b></summary>
<br>

1. Open the **.dmg** and drag **QuietFlow** into **Applications**.
2. The first time, **right-click QuietFlow → Open → Open** (it isn't notarised by Apple yet).
3. Allow the three permissions macOS asks for, then quit and reopen QuietFlow:

   | Permission | Where | Why |
   |---|---|---|
   | Microphone | asked automatically | to hear you |
   | Accessibility | System Settings → Privacy & Security → Accessibility | to paste into other apps |
   | Input Monitoring | System Settings → Privacy & Security → Input Monitoring | to notice the shortcut |

4. For free on-Mac speech recognition, install Whisper once with [Homebrew](https://brew.sh):
   `brew install whisper-cpp`, then press **Download** in Settings → Speech.
5. On a Mac you talk with <kbd>Ctrl</kbd> + <kbd>⌥ Option</kbd>.

</details>

<a name="linux"></a>
<details>
<summary><b>Install on Linux</b></summary>
<br>

Each Linux installer comes for **x64** and **ARM64**, with Whisper and the speech model inside. They
need a Linux from about 2021 on (glibc 2.34+).

| Your Linux | Install |
|---|---|
| Ubuntu, Debian, Kali, Mint, Pop!_OS, Zorin, elementary, MX, Raspberry Pi OS | double-click the `.deb`, or `sudo apt install ./quietflow_1.4.0_amd64.deb` |
| Fedora, openSUSE, RHEL / Rocky / Alma 9+, Nobara | `sudo dnf install ./quietflow-1.4.0-1.x86_64.rpm` (openSUSE: `sudo zypper install ./…rpm`) |
| Arch, Manjaro, EndeavourOS, Garuda, CachyOS | `sudo pacman -U quietflow-1.4.0-1-x86_64.pkg.tar.zst` |
| Any other Linux | `sh QuietFlow-Setup-1.4.0-linux-x64.run` (for everyone) or add `--user` (just for you) |

Every installer adds QuietFlow to the app menu and starts it when you sign in. Remove it with your
package manager, or `sh /opt/quietflow/uninstall.sh` for the universal installer.

> [!NOTE]
> QuietFlow notices the shortcut and pastes through **X11** (Kali, Mint and Xfce use it). On a
> **Wayland** desktop, typing works when `wtype` or `ydotool` is installed, and the shortcut works in
> X11 apps and with the floating bar. For everything, pick the *"… on Xorg"* session at the login screen.

</details>

> [!TIP]
> **Your first five minutes.** Open QuietFlow and follow the short first-start guide (language,
> speech, AI, shortcut). Then click into *Try it here* on Home, hold <kbd>Win</kbd> + <kbd>Shift</kbd>,
> say *"hello, this is my first test"*, and let go. After that it works in every app.

## Highlights

<p align="center">
  <img src="assets/readme/cleanup.svg" width="100%" alt="Talk the way you talk: filler words, stammered repeats and spoken corrections are cleaned up, spoken lists become real lists, and every word you meant is kept.">
</p>

| | |
|---|---|
| ⚡ **Faster** | Whisper stays loaded between dictations, online services are connected while you talk, and short, already clean sentences don't wait for the AI. Each dictation shows how long speech and cleanup took. |
| 🧹 **Cleanup that keeps your meaning** | A built-in pass removes "um"/"uh", stammers and false starts, and handles *"scratch that"* and corrections (*"at 6, actually 7"*, *"Sarah, sorry, I mean Maria"*). If the AI adds or drops words you said, your own words are pasted instead. |
| 🎧 **Meetings** | Meeting notes with **no bot joining the call**: your mic and the computer's sound become "You" and "Others", with a live transcript, *What did I miss?*, bookmarks, templates and export to Markdown, text, JSON, SRT and VTT. |
| 💬 **Ask** | Hold <kbd>Win</kbd> + <kbd>Shift</kbd> + <kbd>A</kbd> and ask. It answers on a floating card, uses the text you selected, sets reminders, keeps lists and can search the web and read answers aloud. |
| ✍️ **Voice edit** | Hold <kbd>Win</kbd> + <kbd>Alt</kbd> + <kbd>Shift</kbd> and say what to change in the selected text, or describe something new to write. |
| ✨ **Rewrites** | Select text, press the keys you gave a rewrite, and the text is rewritten in place: Shorter, Fix grammar only, Bullet points, Friendly email, Translate to English, or your own. |
| 📝 **Notepad, Stats, Help** | Notes with pins and search, reminders and an agenda; time saved, streaks, an activity map and your top apps; every shortcut and voice command on one page. |
| 🌗 **Looks and lives right** | Dark theme (or follow the system), a first-start guide, a tray icon, and shortcuts you record by pressing them. |
| 🔐 **Privacy and security** | Keys in the system's password store, optional encryption of your data, lockdown mode, an access log, retention limits, and one-click export. |

The full list is in [CHANGELOG.md](CHANGELOG.md).

## Tour

Click a page to open it. Every picture uses made-up demo data (`quietflow --demo`), never a real
person's dictations, and follows your GitHub theme (light or dark).

<details open>
<summary><b>🏠 Home</b>: what you've dictated, a box to try it, and your history</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/home-dark.png">
  <img src="docs/screenshots/home-light.png" width="860" alt="Home: words this week, all time and speaking speed, a box to try it, and the history of dictations">
</picture>

The numbers are only for you. History is grouped by day; each entry shows the app it went into, its
word count and how long speech and cleanup took. Filter by app, search as you type, copy an entry
again, or press **Said** to see what you actually said.
</details>

<details>
<summary><b>🎧 Meetings</b>: meeting notes without a bot, and transcripts of any recording</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/meetings-dark.png">
  <img src="docs/screenshots/meetings-light.png" width="860" alt="Meetings: take notes on a meeting, earlier recordings with search and Ask, and transcribe recordings and videos">
</picture>

Works with Zoom, Teams, Google Meet, Webex, Slack or a phone call on speaker. Pick a template
(General, Standup, One-on-one, Interview, Action items), and the notes are written when you stop.
Search and ask across all your meetings, add transcripts from other tools, and turn audio or video
files into text or SRT / VTT captions.
</details>

<details>
<summary><b>✨ Rewrites</b>: rewrite selected text with keys you choose</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/rewrites-dark.png">
  <img src="docs/screenshots/rewrites-light.png" width="860" alt="Rewrites: Shorter, Fix grammar only, Bullet points and more, each with a place for its own keys">
</picture>

Select text in any app, press a rewrite's keys, and the text is rewritten in place. A rewrite has no
keys until you give it some: press **Record keys** next to it. Edit any rewrite, add your own, or
finish each dictation with one. **Before and after** shows what changed.
</details>

<details>
<summary><b>📝 Notepad</b>: notes, pins, reminders and an agenda</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/notepad-dark.png">
  <img src="docs/screenshots/notepad-light.png" width="860" alt="Notepad with notes, pins and search">
</picture>

When there's no text box to type into, your words land here instead of getting lost.
</details>

<details>
<summary><b>📊 Stats</b>: time saved, streaks, activity and where you dictate</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/stats-dark.png">
  <img src="docs/screenshots/stats-light.png" width="860" alt="Stats: words dictated, words a minute, time saved, days in a row, an activity map and the apps you dictate into">
</picture>

Counted only on your computer, from your history. **Save as a picture** to share it.
</details>

<details>
<summary><b>🎨 Tone</b>: how much to clean up, and the tone for each group of apps</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/tone-dark.png">
  <img src="docs/screenshots/tone-light.png" width="860" alt="Tone page">
</picture>

Five cleanup levels, from *As spoken* (exactly what was heard) through *Tidy*, *Correct* and
*Tighten* to *Reword* (the same thing in clean, well-ordered writing), and a tone for team chat,
mail, friends and family, and everything else. QuietFlow sees which app you're typing into and
picks the tone for it.
</details>

<details>
<summary><b>📖 Vocabulary</b>: names and terms to get exactly right</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/vocabulary-dark.png">
  <img src="docs/screenshots/vocabulary-light.png" width="860" alt="Vocabulary page">
</picture>

Passed to the speech engine as hints and to the AI as "spell these exactly like this".
</details>

<details>
<summary><b>✂️ Saved phrases</b>: say a short cue, get the whole phrase</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/phrases-dark.png">
  <img src="docs/screenshots/phrases-light.png" width="860" alt="Saved phrases page">
</picture>

Say *"my email"* and get `you@example.com`; say *"sign off"* and get your usual closing.
</details>

<details>
<summary><b>❓ Help</b>: your shortcuts, voice commands and fixes</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/help-dark.png">
  <img src="docs/screenshots/help-light.png" width="860" alt="Help page with shortcuts, voice commands and troubleshooting">
</picture>
</details>

<details>
<summary><b>⚙️ Settings</b>: General, Speech, AI cleanup, Code, Integrations, System, Privacy</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/settings-dark.png">
  <img src="docs/screenshots/settings-light.png" width="860" alt="Settings page with its tabs and search">
</picture>

The search box finds any option. *Code* adds code casing and symbols (*"camel case user name"*,
*"open paren"*); *Integrations* holds MCP, the local API, pairing with another computer, Ask and
Meetings; *Privacy* holds history limits, encryption, lockdown, logs and updates.
</details>

<details>
<summary><b>🎙️ The floating bar</b>: always there, never in the way</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/bar-dark.png">
  <img src="docs/screenshots/bar-light.png" width="860" alt="The floating bar while waiting, on hover, listening, in voice edit, working and done">
</picture>

A slim handle at the bottom (or top) of the screen in three sizes. Hover and click to dictate with the
mouse; while listening it shows your voice, a timer, cancel and stop; afterwards **Use what I said**
swaps in your exact words. It never takes focus from the app you're typing in.
</details>

## Features

| | |
|---|---|
| 🎙️ **Talk anywhere** | Email, chat, documents, code editors, terminals. Let go and the text appears where your cursor was. |
| 🔓 **No account** | No sign-up, nothing to subscribe to, no server of its own. |
| 🧠 **Your AI, your choice** | Your **Claude**, **ChatGPT** or **Grok** subscription through their official apps, a model **on your own computer**, any of 12 cloud **API keys**, any program, or no AI at all. |
| 🗣️ **Free, private speech** | Whisper runs on your computer with 17 models one click away, the NVIDIA version, or your own model files. Cloud options are there if you want them. |
| 🌍 **Your languages** | Speak any language Whisper knows, switch with a shortcut, or speak anything and get English. |
| 📋 **Lists that stay lists** | *"one … two … three"* becomes a numbered list, pasted as a real list in Word, Outlook, Gmail and Google Docs. |
| ⌨️ **Types like you would** | Pastes or types key by key, puts your clipboard back (pictures and files too), adds smart spacing, and uses <kbd>Shift</kbd> + <kbd>Insert</kbd> in terminals. Per-app rules for level, tone, Enter and rewrites. |
| 🔊 **Sound done right** | Optional start and stop sounds, lowers or mutes other sound while you dictate, trims silence and boosts whispers. |
| 🔌 **Plugs into your tools** | An MCP server for Claude Code, Claude Desktop, Codex, Cursor and OpenClaw, a local API with live events, webhooks, and a command line. |
| 🖥️ **Use another computer's Whisper** | Pair two computers with a code and send speech to the faster one, encrypted, over your own network. |

### Say it while dictating

| Say | You get |
|---|---|
| *"new line"*, *"new paragraph"* | a line break or a new paragraph |
| *"scratch that"* | the sentence before it is removed |
| *"…at 6, actually 7"*, *"no wait"* | only the corrected part is kept |
| *"send"* (at the end) | Enter is pressed after typing |
| *"write for me …"* | describe what you want and it's written for you |
| *"camel case user name"*, *"open paren"* | code casing and symbols (Settings → Code) |
| *"bookmark that"* | a bookmark in the meeting being recorded |

## AI choices

### Select a newer model

Under **Settings → AI cleanup**, choose **ChatGPT subscription (via Codex)** or **OpenAI API key**.
Click **Choose…**, search for **Astra 6.3**, and select `gpt-6.3-astra`. Use **Test with a sample**
to confirm your account can use it. Codex uses your signed-in ChatGPT plan. The OpenAI API is billed separately.

- **Refresh** checks your provider again without changing your selection. Update Codex or Claude Code
  and sign in if your subscription list is out of date.
- **Built-in** entries are documented choices that may require a particular plan. If a model is missing,
  type its exact provider ID in **Model**. Local and cloud lists are searchable too.
- For Claude, choose a family such as `sonnet` to follow Claude Code's default for that family,
  or select a version such as `claude-sonnet-5-5`. For ChatGPT Instant on the OpenAI API, choose `chat-latest`.
- Choose the speech model separately in **Settings → Speech**. Existing saved choices are preserved.


<details>
<summary><b>Speech to text: 10 engines</b></summary>
<br>

| Choice | Cost | Notes |
|---|---|---|
| **Whisper on this PC** (default) | free | Private and offline after a one-time download. 17 models from *Tiny* to *Large v3*, English-only or any language; the installers include *Base (English)*. Stays loaded between dictations. |
| **Whisper server on this PC** | free | Speaches, LocalAI or any OpenAI-compatible local server. |
| **Another computer running QuietFlow** | free | Paired with a code, encrypted, over your network. |
| **Groq Whisper** | free tier | Very fast. Needs a free Groq key. |
| **OpenAI transcription** | pay per minute | GPT-Transcribe for new setups. Select Whisper for file translation into English. Needs an OpenAI key. |
| **Deepgram Nova** | pay per minute | Needs a Deepgram key. |
| **ElevenLabs Scribe** | pay per minute | Needs an ElevenLabs key. |
| **Mistral Voxtral** | pay per minute | Needs a Mistral key. |
| **Any speech program** | | Your own command: `{file}` is replaced with a 16 kHz WAV, and whatever it prints becomes the text. |
| **Custom** | | Any server that speaks the OpenAI audio API. |

</details>

<details>
<summary><b>AI cleanup: 24 services, or none</b></summary>
<br>

| Kind | Choices | You need |
|---|---|---|
| **Subscriptions** | Claude (via Claude Code), ChatGPT (via Codex), Grok / SuperGrok (via the Grok app) | the official app; press **Sign in** once. It's started as soon as you start talking, so it's warm when you finish. |
| **On this PC (free)** | Ollama, LM Studio, Jan, llama.cpp / LocalAI, GPT4All, KoboldCpp, text-generation-webui, vLLM, Msty | the app running. QuietFlow finds them on their usual ports and lists their models. **Set up free local AI** installs Ollama and a small model in one click. |
| **API keys** | Claude, OpenAI, Google Gemini, Groq, Cerebras, OpenRouter, Mistral, DeepSeek, xAI, Together AI, Fireworks, DeepInfra | a key (**Get a key** opens the provider's page). Gemini, Groq and Cerebras have free tiers. |
| **Anything else** | Custom (any OpenAI-compatible address), a program of your choice (command) | an address or a command |
| **Off** | | nothing: you get exactly what the speech engine heard |

**Speed:** *Fastest* uses the quickest model and never waits more than 4 seconds, *Balanced* uses your
model with light thinking, and *Best quality* lets it think. **Never stuck:** if the AI fails, is too
slow or rambles, your words are still typed, tidied by the built-in pass. A 24-sentence test set in
Settings → AI cleanup scores any AI and model (the built-in pass alone scores 24/24).

</details>

<details>
<summary><b>Connect your AI apps (MCP): 19 tools</b></summary>
<br>

QuietFlow is also an **MCP server** (`quietflow --mcp`), so your AI app can ask *"what did I dictate
about the budget yesterday?"* or *"add 'Kubernetes' to my QuietFlow vocabulary"*. In Settings →
Integrations, press **Connect** next to Claude Code, Claude Desktop, ChatGPT / Codex, Cursor or
OpenClaw, or **Copy settings** for a program of your choice. Claude Code can also get a *"Claude has
finished"* hook.

| Area | Tools |
|---|---|
| Dictations | `recent_dictations`, `search_dictations`, `latest_dictation`, `dictation_stats`, `update_dictation`* |
| Voice | `listen` (ask the user and get a spoken answer), `speak`, `transcribe_file` |
| Meetings | `list_meetings`, `meeting_notes`, `search_meetings` |
| Notepad | `list_notes`, `add_note` |
| Vocabulary and saved phrases | `list_vocabulary`, `add_vocabulary_word`, `list_saved_phrases`, `add_saved_phrase` |
| Cleanup and settings | `clean_up_text`, `change_setting`* |

\* only when you allow AI apps to make changes in Settings.

</details>

<details>
<summary><b>Local API, webhooks and the command line</b></summary>
<br>

**Local API** (off until you turn it on in Settings → Integrations): plain HTTP on `127.0.0.1:47811`
with a token. `GET /status`, `/history`, `/latest`, `/models`, `/events` (live), and `POST /start`,
`/stop`, `/toggle`, `/cancel`, `/transcribe`, `/cleanup`. Webhooks and a program of your choice can
run after each dictation.

| Command | Does |
|---|---|
| `quietflow --toggle` / `--start` / `--stop` / `--cancel` | controls the running QuietFlow (needs the local API on) |
| `quietflow --status [--json]` | what it's doing now |
| `quietflow --history [n] [--json]` | your latest dictations |
| `quietflow --record [--seconds N]` | records the microphone and prints the words |
| `quietflow --transcribe file [--format text\|srt\|vtt\|json]` | any audio or video file to text or captions |
| `quietflow --cleanup "some text"` | runs your cleanup AI on a sample |
| `quietflow --cleanup-test [--offline]` | scores the cleanup test set |
| `quietflow --models [--json]` | the Whisper models and which are installed |
| `quietflow --setup-local-whisper` | downloads Whisper and the default speech model |
| `quietflow --find-local-ai` | lists the local AI apps that are running and their models |
| `quietflow --ollama-pull [model]` | installs Ollama if needed and downloads a model |
| `quietflow --mcp` | runs as an MCP server, with no window |
| `quietflow --demo` | opens with made-up sample data (your real data isn't touched) |
| `quietflow --screenshot out.png --page <page> [--theme light\|dark]` | draws one page to a PNG and exits. Pages: `home`, `meetings`, `rewrites`, `notepad`, `stats`, `tone`, `vocabulary`, `phrases`, `settings`, `help`, `bar` |

</details>

## Shortcuts

| Do this | Keys |
|---|---|
| **Talk**: hold, then let go to type | <kbd>Win</kbd> + <kbd>Shift</kbd> |
| **Hands-free**: keeps listening | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd>: press once to start, press again to stop |
| **Mute while you think** (hands-free) | hold <kbd>Space</kbd> |
| **Voice edit**: change the selected text | <kbd>Win</kbd> + <kbd>Alt</kbd> + <kbd>Shift</kbd> |
| **Ask** | <kbd>Win</kbd> + <kbd>Shift</kbd> + <kbd>A</kbd> |
| **Cancel** while recording | <kbd>Esc</kbd> |
| **Paste the last result again**, **copy it**, **paste what you said**, **before and after** | no keys until you record them in Settings → General → Keyboard shortcuts |
| **Each rewrite** (the selection) | no keys until you record them on the Rewrites page |

On a Mac you talk with <kbd>Ctrl</kbd> + <kbd>⌥ Option</kbd> (add <kbd>⌘ Command</kbd> for Voice edit or
<kbd>Shift</kbd> for Ask), and hands-free is <kbd>⌘ Command</kbd> + <kbd>Shift</kbd> + <kbd>Space</kbd>. On Linux,
<kbd>Win</kbd> is <kbd>Super</kbd>. Other talk keys to pick from include <kbd>Ctrl</kbd> + <kbd>Alt</kbd>,
<kbd>Right Alt</kbd>, <kbd>F9</kbd> and a mouse side button. To set any other shortcut (pause, switch language,
meeting bookmark, dictate into the Notepad…), press **Record keys** in Settings → General, then the
keys you want. Mouse side buttons work there too, and the talk keys can also work by tap or double-tap.

## How it works

```mermaid
flowchart LR
    A(["Hold the shortcut"]) --> B["Record the mic<br/>16 kHz"]
    B --> C(["Let go"])
    C --> D["Speech to text<br/>vocabulary words as hints"]
    D --> E["Built-in cleanup<br/>fillers, repeats, corrections"]
    E --> F["AI cleanup<br/>level and tone for this app"]
    F --> G["Saved phrases and rewrites"]
    G --> H(["Typed into your app"])
    A -. "AI app warmed up while you talk" .-> F
```

1. A background thread watches the keyboard. When the shortcut goes down, recording starts, and the
   cleanup AI is started at the same moment so it's ready when you finish.
2. Only the silence before and after you speak is trimmed. Very long dictations are split into pieces.
3. The built-in pass removes filler words and applies spoken corrections, then the AI cleans up with
   your level, tone and vocabulary. An answer that drops or invents words is set aside for your own.
4. Your clipboard is set aside, the text (plus a formatted copy for lists) is pasted into the app you
   were in, and your clipboard is put back afterwards.
5. The dictation engine reports in every few seconds; if it stops answering, it's restarted.

## Privacy

- **Everything stays on your computer** unless you pick a cloud service. With Whisper on this PC and
  a local AI, nothing leaves your computer at all.
- With a subscription or API key, your recording and/or text goes **only** to the provider you chose,
  under your own account.
- **No analytics, no telemetry, no account, no server of its own.** It only looks for updates when
  you press **Check for updates** (Settings → Privacy, from a GitHub repository you set), and every
  download is checked against the release's SHA-256 checksums before it's installed.
- API keys live in the **system's password store**: Windows Credential Manager, the macOS Keychain,
  or the Linux Secret Service (when `secret-tool` is installed). On Windows your data file can also be
  **encrypted** for your account, optionally with a password.
- **Lockdown mode** allows only services on this computer (or a paired one); organisations can
  enforce it with a policy. There's an access log, retention limits for dictations and recordings, a
  **Save nothing** switch, and export to Markdown, text, JSON or ZIP.

<details>
<summary><b>Troubleshooting</b></summary>
<br>

| Problem | Fix |
|---|---|
| Nothing is typed | Make sure the cursor is in a text box. Some apps don't take pastes: Settings → System → Typing the result → *type it key by key*. With no text box, the words go to the Notepad. |
| The shortcut does nothing | Resume QuietFlow if paused. Open **Settings → General → Keyboard shortcuts → Test shortcut** to check the keys with the microphone off. Try **F9** if Windows misses a key. On a Mac, allow Accessibility and Input Monitoring. |
| Recording starts and stops without typing | Click **Start dictation** on Home, speak, then click **Finish**. If the meter stays flat, check **Settings → General → Microphone** and allow desktop apps in Windows **Settings → Privacy & security → Microphone**. If the words appear in History, check **Settings → System → Typing the result**. |
| It hears the wrong words | Add names and terms to your Vocabulary, pick a bigger Whisper model, or set your language instead of *detect automatically*. A closer microphone helps most. |
| It's slow | Use a smaller Whisper model, the NVIDIA version, or Speed → *Fastest*. Settings → AI cleanup → *Speed check* tells you how long the AI takes. |
| No microphone | Plug it in and pick it in Settings → General → Microphone; it appears without restarting. On Windows, allow microphone access for desktop apps. |
| The AI changed my meaning | QuietFlow pastes your own words when the AI adds words you didn't say. Lower the level in Tone, or run the test set in Settings → AI cleanup. |
| SmartScreen or Defender warns | The installer isn't code-signed yet: **More info → Run anyway**, or build it yourself. |
| Something else | Help → **Report a problem** saves a zip on your Desktop with the logs and settings (no keys, no history). |

</details>

## Build it yourself

You need [Rust](https://rustup.rs) (stable).

```sh
cargo build --release      # the app: target/release/quietflow(.exe)
cargo test                 # the unit tests
target/release/quietflow --cleanup-test --offline   # the 24-sentence cleanup test set
```

| System | Make the installers | Result |
|---|---|---|
| Windows | `tools\windows-installer.cmd all` (needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) and the Visual Studio C++ build tools for x64 and ARM64: `tools\install-buildtools.cmd`). `tools\test-windows-installer.cmd all` installs each one silently, checks it and uninstalls it. | `dist\QuietFlow-Setup-<version>-windows-{x64,arm64}.exe` |
| Linux | `bash tools/linux-installers.sh all` as root on Debian/Ubuntu (from Windows: `tools\linux-installers.cmd all`, through WSL). `bash tools/linux-test-installers.sh` tests them. | `.deb`, `.rpm`, `.pkg.tar.zst` and `.run`, each for x64 and ARM64 |
| macOS | `bash tools/macos-package.sh` | `dist/QuietFlow-<version>-macos-<arch>.dmg` |

**Automatic releases.** Pushing a version tag (like `v1.4.0`) runs
[`.github/workflows/release.yml`](.github/workflows/release.yml): it tests and builds the Windows
(x64, ARM64), Linux (x64, ARM64) and macOS (Apple silicon, Intel) installers on GitHub's machines,
writes `SHA256SUMS.txt` and attaches everything to the release.

<details>
<summary><b>Project layout</b></summary>
<br>

```
src/
  main.rs           start-up and the command line
  ui.rs             the window and sidebar
  pages.rs          Meetings, Stats, Rewrites, Notepad, Help, first-start guide
  settings_ui.rs    Settings (General, Speech, AI cleanup, Code, Integrations, System, Privacy)
  bar.rs            the floating bar
  controller.rs     the dictation engine: record → transcribe → clean up → paste
  cleanup.rs        the built-in cleanup pass, the safety check on AI answers, the test set
  prompt.rs         instructions for the AI, built-in tidy-up, lists, saved phrases
  hotkey.rs         global shortcuts
  audio.rs          microphone and computer-sound capture
  sysaudio.rs       lowering or muting other sound while dictating
  local_whisper.rs  Whisper on this PC: models, downloads, keeping it loaded
  local_ai.rs       local AI apps (Ollama, LM Studio…): finding, installing, models
  providers.rs      online speech and AI services
  providers/catalog.rs    Account model lists and built-in choices
  cli.rs            Claude Code / Codex / Grok subscription apps
  assistant.rs      Ask
  meetings.rs       Meetings: recording, transcripts, notes, exports
  mcp.rs            the MCP server and one-click connections
  api.rs            the local API and pairing with another computer
  store.rs          settings, history, vocabulary, saved phrases, notes (one JSON file)
  keystore.rs       keys in the system's password store
  secure.rs         encrypting the data file
  system.rs         start at sign-in, policies, logs, updates, tray icon
  theme.rs          light and dark themes
  languages.rs      the languages Whisper understands
  richtext.rs       formatted (HTML) clipboard copy for lists
  winapi.rs         keyboard, clipboard and window helpers (Windows / macOS / Linux)
  icon_art.rs       the app icon, drawn in code
assets/icons/       app icon sizes and the Windows installer's pictures
assets/readme/      this page's graphics
installer/          the Windows (Inno Setup) and Linux installer scripts
tools/              build, test, package and upload scripts
docs/               the screenshots (tools\guide-screenshots.cmd)
.github/workflows/  release.yml: builds and tests every installer on GitHub's machines
```

</details>

## Help test it

Found something that doesn't work, or have an idea? [Open an issue](../../issues/new/choose). The form
asks for your system, the QuietFlow version and what happened.

> [!WARNING]
> Issues are public. Don't paste API keys, passwords or private dictations. Help → **Report a problem**
> saves a zip with the logs; look inside before attaching it.

## License

QuietFlow is free to use, change and share for any **noncommercial** purpose: personal use, hobby
projects, learning, testing, research, and use by schools, charities and public institutions. Nobody
may sell it or use it for commercial purposes. The full terms are the
[PolyForm Noncommercial License 1.0.0](LICENSE.md).

---

<p align="center">
  <sub>QuietFlow is written in Rust with <a href="https://github.com/emilk/egui">egui</a>.
  Version history: <a href="CHANGELOG.md">CHANGELOG.md</a>.
  License: <a href="LICENSE.md">PolyForm Noncommercial 1.0.0</a> ·
  <a href="THIRD_PARTY_NOTICES.md">third-party notices</a>.</sub>
</p>
