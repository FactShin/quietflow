# Changelog

## 1.4.0

QuietFlow 1.4.0 brings current AI models to the picker and includes the Windows dictation fixes from 1.3.1.

### Choose a model

1. Open **Settings → AI cleanup** and select **ChatGPT subscription (via Codex)** or **OpenAI API key**.
2. Click **Choose…**, search for **Astra 6.3**, and select `gpt-6.3-astra`.
3. Use **Test with a sample** to check access. For a ChatGPT plan, update Codex and sign in. API keys use separate billing.

### What changed

- Search by name or ID, refresh the provider list, or enter an exact ID. Refresh keeps your selection. Built-in choices remain visible when a list is stale or unavailable. Access depends on your account.
- Added GPT-6.3 Astra, GPT-6.2 Sol, GPT-6.1 Terra, GPT-6 Luna, Claude Fable 5.2, and Claude Opus, Sonnet and Haiku 5.5. The OpenAI API also offers `chat-latest` for ChatGPT Instant.
- Updated requests for OpenAI and Claude, improved cloud model discovery, and added GPT-Transcribe for recorded speech. Your existing settings stay in place.
- Fixed missed Windows shortcuts, improved quiet speech handling and added microphone feedback, **Test shortcut**, and **Start dictation** on Home.
- Fixed Apple silicon update detection for future releases.

### Downloads

- **Windows 10/11** — choose `windows-x64.exe` for Intel or AMD, or `windows-arm64.exe` for Snapdragon. Windows installers are unsigned.
- **macOS** — choose `macos-arm64.dmg` for Apple silicon or `macos-x86_64.dmg` for Intel. On Apple silicon, download this version directly if the previous updater misses it.
- **Linux** — choose the x64 or ARM64 build for Debian/Ubuntu, RPM, Arch, or the universal `.run` installer.

Use `SHA256SUMS.txt` to verify the installers.

## 1.3.1

- Windows shortcuts respond to both key events and polling. Hold Win and press Shift again
  to dictate a second time. Mouse buttons also work as the hands-free shortcut.
- In Settings → General, use **Test shortcut** to check the talk keys with the microphone off.
  Recording a new shortcut no longer triggers other actions.
- Home now offers **Start dictation**, **Finish**, a microphone name and a live input meter.
- Quiet speech gets boosted before the silence check. QuietFlow tries the selected default
  microphone before its backups and explains short recordings, missing audio and empty transcripts.
- If Windows refuses focus or the paste shortcut, QuietFlow leaves the words on the clipboard
  for a manual paste.

## 1.3.0

The first public release.

**Dictation**

- Hold Win + Shift (Ctrl + Option on a Mac), talk, and let go: your words are typed into the app
  you're in. For hands-free, press Ctrl + Alt + Space (Cmd + Shift + Space on a Mac) once to start
  listening and again to stop.
- Speech to text with Whisper on your own computer (17 models, one click each) or an online
  speech service.
- A built-in cleanup pass removes filler words, stammers and false starts and applies spoken
  corrections. An AI you choose can clean up further, with a level and a tone for each group of apps.
  If the AI adds or drops words you said, your own words are pasted instead.
- Vocabulary, saved phrases, replacements, spoken punctuation and lists, code casing and symbols.

**More than dictation**

- Voice edit rewrites the selected text from a spoken instruction; Ask answers questions on a
  floating card; Rewrites change the selection with keys you choose.
- Meetings records meetings without a bot joining the call. Notepad keeps notes and
  reminders. Stats shows what you dictated and how fast.

**Your AI**

- Claude, ChatGPT or Grok subscriptions through their own apps, local AI apps (Ollama, LM Studio
  and others), cloud API keys, any program, or no AI at all.
- An MCP server with 19 tools for AI apps, a local API and a command line.

**Privacy**

- No account, analytics or telemetry. Keys live in the system's password store. Optional
  encryption of the data file, lockdown mode, an access log, retention limits and export.
- Two computers can be paired with a six-digit code so one uses the other's speech engine. The
  code is never sent over the network, and everything the two exchange is encrypted.

**Installers**

- Windows (x64 and ARM64), macOS (Apple silicon and Intel) and Linux (.deb, .rpm, Arch package
  and a universal installer, each for x64 and ARM64). All include offline speech recognition.
