# Changelog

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
