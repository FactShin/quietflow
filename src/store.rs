//! Settings, history, vocabulary, saved phrases, notes and everything else, saved as one JSON file.
//! API keys go into the system's password store when it has one (keystore.rs); on Windows the
//! file can be encrypted for this account, optionally with a password (secure.rs).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Speech-to-text presets: (id, label, address, model).
pub const SPEECH_PRESETS: &[(&str, &str, &str, &str)] = &[
    ("local_whisper", "Whisper on this PC (free, private, no key)", "", ""),
    ("local", "Whisper server on this PC (Speaches, LocalAI…)", "http://127.0.0.1:8000/v1", "Systran/faster-whisper-small"),
    ("remote", "Another computer running QuietFlow (paired)", "", ""),
    ("groq", "Groq Whisper (free tier key, very fast)", "https://api.groq.com/openai/v1", "whisper-large-v3-turbo"),
    ("openai", "OpenAI transcription (API key)", "https://api.openai.com/v1", "gpt-transcribe"),
    ("deepgram", "Deepgram Nova (API key)", "https://api.deepgram.com/v1", "nova-3"),
    ("elevenlabs", "ElevenLabs Scribe (API key)", "https://api.elevenlabs.io/v1", "scribe_v1"),
    ("mistral", "Mistral Voxtral (API key)", "https://api.mistral.ai/v1", "voxtral-mini-latest"),
    ("command", "Any speech program on this PC (command)", "", ""),
    ("custom", "Custom (OpenAI-compatible)", "", ""),
];

/// AI cleanup presets: (id, label, address, model). A blank model on a local app means "the best
/// model it has" (see local_ai::best_model).
/// Subscription presets run the official apps (Claude Code, Codex, Grok) signed in with the plan.
pub const CLEANUP_PRESETS: &[(&str, &str, &str, &str)] = &[
    ("claude_sub", "Claude subscription (via Claude Code)", "", ""),
    ("chatgpt_sub", "ChatGPT subscription (via Codex)", "", ""),
    ("grok_sub", "Grok / SuperGrok subscription (via Grok app)", "", ""),
    ("ollama", "Ollama (free, on this PC)", "http://127.0.0.1:11434/v1", ""),
    ("lmstudio", "LM Studio (on this PC)", "http://127.0.0.1:1234/v1", ""),
    ("jan", "Jan (on this PC)", "http://127.0.0.1:1337/v1", ""),
    ("llamacpp", "llama.cpp server / LocalAI (on this PC)", "http://127.0.0.1:8080/v1", ""),
    ("gpt4all", "GPT4All (on this PC)", "http://127.0.0.1:4891/v1", ""),
    ("koboldcpp", "KoboldCpp (on this PC)", "http://127.0.0.1:5001/v1", ""),
    ("textgen", "text-generation-webui (on this PC)", "http://127.0.0.1:5000/v1", ""),
    ("vllm", "vLLM (on this PC or your server)", "http://127.0.0.1:8000/v1", ""),
    ("msty", "Msty (on this PC)", "http://127.0.0.1:10000/v1", ""),
    ("anthropic", "Claude API key", "https://api.anthropic.com", "claude-haiku-5-5"),
    ("openai", "OpenAI API key", "https://api.openai.com/v1", "gpt-4o-mini"),
    ("gemini", "Google Gemini API key (free tier)", "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-2.5-flash"),
    ("groq", "Groq API key (very fast, free tier)", "https://api.groq.com/openai/v1", "llama-3.1-8b-instant"),
    ("cerebras", "Cerebras API key (very fast, free tier)", "https://api.cerebras.ai/v1", "llama3.1-8b"),
    ("openrouter", "OpenRouter API key (hundreds of models)", "https://openrouter.ai/api/v1", "openai/gpt-4o-mini"),
    ("mistral", "Mistral API key", "https://api.mistral.ai/v1", "mistral-small-latest"),
    ("deepseek", "DeepSeek API key", "https://api.deepseek.com/v1", "deepseek-chat"),
    ("xai", "xAI Grok API key", "https://api.x.ai/v1", "grok-3-mini"),
    ("together", "Together AI API key", "https://api.together.xyz/v1", "meta-llama/Llama-3.3-70B-Instruct-Turbo"),
    ("fireworks", "Fireworks AI API key", "https://api.fireworks.ai/inference/v1", "accounts/fireworks/models/llama-v3p1-8b-instruct"),
    ("deepinfra", "DeepInfra API key", "https://api.deepinfra.com/v1/openai", "meta-llama/Meta-Llama-3.1-8B-Instruct"),
    ("custom", "Custom (any OpenAI-compatible address)", "", ""),
    ("command", "A program of your choice (command)", "", ""),
    ("off", "Off (paste the plain transcript)", "", ""),
];

/// Heading a preset is listed under in the pickers.
pub fn preset_group(preset: &str, speech: bool) -> &'static str {
    match preset {
        "claude_sub" | "chatgpt_sub" | "grok_sub" => "Your subscription (no key)",
        "local_whisper" | "local" => "On this PC (free, private)",
        "remote" => "On your network",
        p if !speech && crate::local_ai::is_local(p) => "On this PC (free, private)",
        "custom" | "command" | "off" => "Other",
        _ => "Cloud (API key)",
    }
}

/// True for services that send words or sound off this computer (blocked in lockdown mode).
pub fn is_cloud(preset: &str, speech: bool) -> bool {
    match preset {
        "local_whisper" | "local" | "remote" | "command" | "off" => false,
        p if !speech && crate::local_ai::is_local(p) => false,
        "claude_sub" | "chatgpt_sub" | "grok_sub" => true,
        "custom" => false, // the person gave the address; treated as theirs
        _ => true,
    }
}

/// Cleanup levels, from the lightest touch to the heaviest: (id, label, what it does).
pub const LEVELS: &[(&str, &str, &str)] = &[
    ("verbatim", "As spoken", "Your words are typed just as the speech engine heard them."),
    ("tidy", "Tidy", "Adds punctuation and capital letters and takes out “um” and “uh”."),
    ("correct", "Correct", "Tidy, and also mends grammar, repeated words and changes of mind (“at 6, no, 7”)."),
    ("tighten", "Tighten", "Correct, and also trims wordy sentences and sets out paragraphs and lists."),
    ("reword", "Reword", "Says the same thing again as clear, well-ordered writing."),
];

/// The level a new installation starts with, and the one used when a level isn't known.
pub const DEFAULT_LEVEL: &str = "correct";

/// The tone used when none is chosen.
pub const DEFAULT_TONE: &str = "standard";

/// Writing tones: (id, label, a short description shown on the Tone page).
pub const TONES: &[(&str, &str, &str)] = &[
    ("standard", "Standard", "Plain, correct writing."),
    ("professional", "Professional", "Polite and precise, no slang."),
    ("friendly", "Friendly", "Warm and personal."),
    ("texting", "Texting", "Short and informal, like a message to a friend."),
    ("upbeat", "Upbeat", "Energetic and positive."),
    ("concise", "Concise", "As few words as possible."),
];

/// Groups of apps that can each have their own tone: name and the apps it covers.
pub const CATEGORIES: &[(&str, &str)] = &[
    ("Team chat", "Slack, Teams, Discord"),
    ("Mail", "Outlook, Gmail, Thunderbird"),
    ("Friends and family", "WhatsApp, Signal, Telegram"),
    ("Everything else", "Every other app"),
];

/// Meeting note templates: (id, label, what the summary should hold).
pub const MEETING_TEMPLATES: &[(&str, &str, &str)] = &[
    ("general", "General", "a short overview, the topics discussed, decisions made, and next steps"),
    ("standup", "Standup", "for each person: what they did, what they'll do next, and blockers"),
    ("one_on_one", "One-on-one", "topics raised, feedback given, agreements, and follow-ups for each person"),
    ("interview", "Interview", "the candidate's background, strengths, concerns, answers to key questions, and next steps"),
    ("actions", "Action items", "only the action items, each with its owner and deadline when they were said"),
];

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct ServiceCfg {
    pub preset: String,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

/// A rule for one app or website: anything left blank uses the normal setting.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(default)]
pub struct AppRule {
    /// Matched against the program name and window title (case-insensitive), e.g. "slack" or "github.com".
    pub matches: String,
    pub level: String,
    pub tone: String,
    /// "" | "paste" | "type" | "copy"
    pub output: String,
    pub enter: bool,
    /// Rewrite to run on every dictation in this app.
    pub transform: String,
    /// "" (type it) | "webhook" | "program" | "assistant"
    pub deliver: String,
}

/// Another computer allowed to use this one's speech engine.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(default)]
pub struct PairedDevice {
    pub name: String,
    pub token: String,
    pub added: i64,
    pub last_seen: i64,
    pub last_ip: String,
    pub requests: u64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub speech: ServiceCfg,
    pub language: String,
    pub cleanup: ServiceCfg,
    pub level: String,
    pub tones: Vec<String>,
    pub ptt_combo: u8,
    pub mic: String,
    pub auto_paste: bool,
    pub restore_clipboard: bool,
    /// "fast", "balanced" or "quality" (see SPEEDS).
    pub speed: String,
    /// Keep a small bar at the bottom of the screen that can be clicked to dictate.
    pub show_bar: bool,
    /// Missing in files from older versions, which then read as 0.
    pub settings_version: u32,
    /// Set once QuietFlow has looked for a working AI on this computer (first start).
    pub ai_auto_checked: bool,
    /// The person closed the "no AI found" note on Home.
    pub ai_notice_dismissed: bool,

    // ---- Shortcuts (Windows virtual-key codes on every system; see hotkey.rs)
    /// The hold-to-talk keys when ptt_combo is hotkey::CUSTOM_COMBO.
    pub ptt_keys: Vec<i32>,
    /// "hold" (hold to talk), "hold_or_tap" (a quick tap starts hands-free, the next tap stops) or
    /// "double_tap" (double-tap locks hands-free, a quick third tap cancels).
    pub press_mode: String,
    pub command_keys: Vec<i32>,
    pub ask_keys: Vec<i32>,
    /// Dictate with AI cleanup, when cleanup runs only on its own shortcut.
    pub cleanup_keys: Vec<i32>,
    pub scratch_keys: Vec<i32>,
    /// Hands-free: one press starts listening, the next press stops.
    pub handsfree_keys: Vec<i32>,
    pub paste_last_keys: Vec<i32>,
    pub copy_last_keys: Vec<i32>,
    pub paste_raw_keys: Vec<i32>,
    pub before_after_keys: Vec<i32>,
    pub pause_keys: Vec<i32>,
    pub language_keys: Vec<i32>,
    pub bookmark_keys: Vec<i32>,
    /// QuietFlow is paused: only the pause shortcut and the window work.
    pub paused: bool,
    /// Longest recording in minutes (0 = no limit); a warning shows 30 s before.
    pub max_minutes: u32,
    /// Shorter recordings are ignored.
    pub min_ms: u32,
    /// Hold Space during hands-free dictation to mute the microphone while thinking.
    pub space_mute: bool,
    /// "Write for me …" at the start of a dictation writes text from the description.
    pub wake_phrase: bool,

    // ---- Microphone and sound
    /// Preferred microphones, best first; the first one plugged in is used.
    pub mic_order: Vec<String>,
    pub tones_on: bool,
    /// Sound from other apps while dictating: "off", "reduce" or "mute" (restored afterwards).
    pub duck: String,
    pub trim_silence: bool,
    pub boost_quiet: bool,
    /// Hands-free stops by itself after this many seconds of silence (0 = never).
    pub silence_stop_secs: f32,

    // ---- Speech
    /// "Languages I speak", cycled by the language shortcut; `language` is the one in use ("" = detect).
    pub languages: Vec<String>,
    pub translate_english: bool,
    /// Write the result in this language whatever was spoken ("" = the spoken one).
    pub output_language: String,
    pub local_fallback: bool,
    pub live_preview: bool,
    pub whisper_gpu: bool,
    /// 0 = automatic.
    pub whisper_threads: u32,
    /// Keep Whisper running with the model loaded between dictations (much quicker; uses memory).
    pub keep_whisper_loaded: bool,
    /// Extra folder with Whisper model files (used where they are, not copied).
    pub models_folder: String,
    /// Speech model used for meetings ("" = the dictation one).
    pub meeting_model: String,

    // ---- Typing the result
    /// "paste", "type" or "copy".
    pub output_method: String,
    pub restore_ms: u32,
    pub auto_enter: bool,
    pub smart_spacing: bool,
    /// Windows: keep pictures and files on the clipboard too, not only text.
    pub keep_rich_clipboard: bool,
    /// Inline voice commands: "new line", "new paragraph", "scratch that", "send".
    pub inline_commands: bool,

    // ---- Look
    /// "system", "light" or "dark".
    pub theme: String,
    /// "bottom", "top" or "none".
    pub bar_position: String,
    /// "small", "medium" or "large".
    pub bar_size: String,
    pub toasts: bool,
    pub onboarded: bool,

    // ---- AI cleanup
    /// "always" or "shortcut" (only when dictating with the cleanup shortcut).
    pub cleanup_when: String,
    /// The person's own instructions for each app group (same order as CATEGORIES).
    pub custom_styles: Vec<String>,
    pub speech_notes: String,
    pub writing_samples: String,
    /// Give the AI the app name and window title, so names shown on screen come out correctly.
    pub use_context: bool,
    /// "" (automatic: light thinking unless Best quality), "low", "medium" or "high".
    pub reasoning: String,
    /// Don't call the AI when QuietFlow's own pass leaves nothing for it to fix.
    pub skip_clean: bool,
    /// Longest wait for the AI in seconds before QuietFlow's own tidy-up is used (0 = no limit;
    /// "Fastest" then waits at most FAST_AI_WAIT_SECS).
    pub ai_wait_secs: f32,
    pub app_rules: Vec<AppRule>,

    // ---- Vocabulary and code
    pub sound_match: bool,
    pub dev_vocab: bool,
    pub code_syntax: bool,
    pub spoken_symbols: bool,
    /// Code editors: "file dot ts" → file.ts and variable_names spoken with "underscore".
    pub code_names: bool,
    /// Cursor / Windsurf chat: a file name that is said is typed as a mention (@main.rs).
    pub file_mentions: bool,

    // ---- Rewrites
    pub auto_transform: String,
    pub transforms_seeded: bool,

    // ---- Assistant
    pub assistant_name: String,
    /// "short", "medium" or "long".
    pub assistant_reply: String,
    pub speak_answers: bool,
    pub assistant_memory_on: bool,
    /// "off", "duckduckgo", "brave", "tavily" or "searxng".
    pub web_search: String,
    pub web_search_key: String,
    pub web_search_url: String,
    /// Minutes before an appointment to remind.
    pub remind_before_mins: u32,

    // ---- Meetings
    pub meeting_template: String,
    /// "bullets", "todos" or "owners".
    pub meeting_output: String,
    pub meeting_consent_ack: bool,
    pub meeting_block_dictation: bool,
    pub meeting_system_audio: bool,
    pub call_detection: bool,

    // ---- History and privacy
    pub save_history: bool,
    pub keep_audio: bool,
    pub retention_days: u32,
    pub retention_count: u32,
    pub audio_budget_mb: u32,
    pub audio_days: u32,
    pub encrypt_history: bool,
    pub lockdown: bool,
    pub use_keychain: bool,
    pub access_log: bool,

    // ---- System
    pub launch_at_login: bool,
    pub start_minimized: bool,
    pub tray_icon: bool,
    pub close_to_tray: bool,
    pub debug_log: bool,
    /// GitHub "owner/name" to look for updates in ("" = don't look).
    pub update_repo: String,
    /// "stable" or "beta".
    pub update_channel: String,

    // ---- Integrations
    pub api_on: bool,
    pub api_port: u16,
    pub api_token: String,
    /// Let paired computers on the network use this one's speech engine.
    pub lan_server: bool,
    pub paired: Vec<PairedDevice>,
    pub webhook_url: String,
    pub hook_command: String,
    /// Let AI apps (MCP) edit history and change chosen settings.
    pub mcp_write: bool,
}

/// Speed choices: (id, label, explanation).
pub const SPEEDS: &[(&str, &str, &str)] = &[
    ("fast", "Fastest", "Quickest models, light thinking and shorter instructions; very short phrases skip the AI, and after 4 s QuietFlow's own tidy-up is typed. Best for everyday messages."),
    ("balanced", "Balanced", "Your chosen model with light thinking."),
    ("quality", "Best quality", "Your chosen model at full strength. Slower."),
];
/// Phrases this short skip the AI in "Fastest" mode.
pub const FAST_SKIP_WORDS: usize = 3;
/// "Fastest" never waits longer than this for the AI (unless a limit is set); after that
/// QuietFlow's own tidy-up is pasted.
pub const FAST_AI_WAIT_SECS: f32 = 4.0;

/// Bumped when a file from an older version needs a one-time change (see `after_load`).
pub const SETTINGS_VERSION: u32 = 4;

/// Windows virtual-key codes used for the default shortcuts.
mod vk {
    pub const SHIFT: i32 = 0x10;
    pub const CTRL: i32 = 0x11;
    pub const ALT: i32 = 0x12;
    pub const SPACE: i32 = 0x20;
    /// The letter A.
    pub const A: i32 = 0x41;
    pub const WIN: i32 = 0x5B;
}

impl ServiceCfg {
    /// This cleanup preset with its default address and model.
    pub fn blank(mut self) -> Self {
        if let Some(p) = CLEANUP_PRESETS.iter().find(|p| p.0 == self.preset) {
            self.base_url = p.2.into();
            self.model = p.3.into();
        }
        self
    }
}

impl Default for ServiceCfg {
    fn default() -> Self {
        let p = SPEECH_PRESETS[0];
        Self { preset: p.0.into(), base_url: p.2.into(), model: p.3.into(), api_key: String::new() }
    }
}

impl Default for Settings {
    fn default() -> Self {
        use vk::*;
        let c = CLEANUP_PRESETS[0];
        Self {
            speech: ServiceCfg::default(),
            language: String::new(),
            cleanup: ServiceCfg { preset: c.0.into(), base_url: c.2.into(), model: c.3.into(), api_key: String::new() },
            level: DEFAULT_LEVEL.into(),
            tones: vec![DEFAULT_TONE.into(); 4],
            ptt_combo: crate::hotkey::DEFAULT_COMBO,
            mic: String::new(),
            auto_paste: true,
            restore_clipboard: true,
            speed: "fast".into(),
            show_bar: true,
            settings_version: SETTINGS_VERSION,
            ai_auto_checked: false,
            ai_notice_dismissed: false,
            ptt_keys: crate::hotkey::default_ptt_keys(),
            press_mode: "hold".into(),
            // Voice edit and Ask: the talk keys plus one more.
            command_keys: [crate::hotkey::default_ptt_keys(), vec![if cfg!(target_os = "macos") { WIN } else { ALT }]].concat(),
            ask_keys: [crate::hotkey::default_ptt_keys(), vec![if cfg!(target_os = "macos") { SHIFT } else { A }]].concat(),
            cleanup_keys: vec![],
            scratch_keys: vec![],
            // Hands-free stands on its own: one press starts listening, the next press stops.
            handsfree_keys: if cfg!(target_os = "macos") { vec![WIN, SHIFT, SPACE] } else { vec![CTRL, ALT, SPACE] },
            // These start without keys; people record their own in Settings.
            paste_last_keys: vec![],
            copy_last_keys: vec![],
            paste_raw_keys: vec![],
            before_after_keys: vec![],
            pause_keys: vec![],
            language_keys: vec![],
            bookmark_keys: vec![],
            paused: false,
            max_minutes: 30,
            min_ms: 300,
            space_mute: true,
            wake_phrase: true,
            mic_order: vec![],
            tones_on: false,
            duck: "off".into(),
            trim_silence: true,
            boost_quiet: true,
            silence_stop_secs: 0.0,
            languages: vec![],
            translate_english: false,
            output_language: String::new(),
            local_fallback: true,
            live_preview: false,
            whisper_gpu: true,
            whisper_threads: 0,
            keep_whisper_loaded: true,
            models_folder: String::new(),
            meeting_model: String::new(),
            output_method: "paste".into(),
            restore_ms: 450,
            auto_enter: false,
            smart_spacing: true,
            keep_rich_clipboard: true,
            inline_commands: true,
            theme: "system".into(),
            bar_position: "bottom".into(),
            bar_size: "medium".into(),
            toasts: true,
            onboarded: false,
            cleanup_when: "always".into(),
            custom_styles: vec![String::new(); 4],
            speech_notes: String::new(),
            writing_samples: String::new(),
            use_context: true,
            reasoning: String::new(),
            skip_clean: true,
            ai_wait_secs: 0.0,
            app_rules: vec![],
            sound_match: true,
            dev_vocab: false,
            code_syntax: true,
            spoken_symbols: true,
            code_names: true,
            file_mentions: true,
            auto_transform: String::new(),
            transforms_seeded: false,
            assistant_name: "Quill".into(),
            assistant_reply: "short".into(),
            speak_answers: false,
            assistant_memory_on: true,
            web_search: "off".into(),
            web_search_key: String::new(),
            web_search_url: String::new(),
            remind_before_mins: 10,
            meeting_template: "general".into(),
            meeting_output: "bullets".into(),
            meeting_consent_ack: false,
            meeting_block_dictation: true,
            meeting_system_audio: true,
            call_detection: true,
            save_history: true,
            keep_audio: true,
            retention_days: 0,
            retention_count: 0,
            audio_budget_mb: 500,
            audio_days: 7,
            encrypt_history: false,
            lockdown: false,
            use_keychain: true,
            access_log: true,
            launch_at_login: true,
            start_minimized: false,
            tray_icon: true,
            close_to_tray: false,
            debug_log: false,
            update_repo: String::new(),
            update_channel: "stable".into(),
            api_on: false,
            api_port: 47811,
            api_token: String::new(),
            lan_server: false,
            paired: vec![],
            webhook_url: String::new(),
            hook_command: String::new(),
            mcp_write: false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Entry {
    pub ts: i64,
    pub raw: String,
    pub text: String,
    pub app: String,
    pub words: usize,
    pub secs: f32,
    /// How long it took from letting go to having the text, in milliseconds.
    pub ms: u64,
    /// Of that: turning speech into words, and the AI's cleanup (0 when it wasn't used).
    pub speech_ms: u64,
    pub polish_ms: u64,
    /// Saved recording (file name in the audio folder), for playing, retrying and re-transcribing.
    pub audio: String,
    /// "dictate", "command", "ask", "transform", "scratch".
    pub mode: String,
    /// A recording cancelled with Esc (kept so it can be recovered).
    pub dismissed: bool,
    /// Transcription failed; the recording is kept for Retry.
    pub failed: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Snippet {
    pub cue: String,
    pub text: String,
}

/// Say `from`, get `to` (whole words, any case).
#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Replacement {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Transform {
    pub name: String,
    pub description: String,
    pub prompt: String,
    pub keys: Vec<i32>,
    pub builtin: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub text: String,
    pub ts: i64,
    pub pinned: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Reminder {
    pub id: i64,
    pub text: String,
    /// When (Unix seconds, local time of day as said).
    pub due: i64,
    /// "reminder" or "appointment".
    pub kind: String,
    pub done: bool,
    pub notified: bool,
}

/// The built-in rewrites, in the order the Rewrites page lists them. None has a shortcut until
/// the person records one.
pub fn builtin_transforms() -> Vec<Transform> {
    let t = |name: &str, description: &str, prompt: &str, keys: Vec<i32>| Transform {
        name: name.into(),
        description: description.into(),
        prompt: prompt.into(),
        keys,
        builtin: true,
    };
    vec![
        t("Shorter", "Say it in fewer words", "Make the text about half as long. Keep every fact and request.", vec![]),
        t("Fix grammar only", "Spelling, grammar, punctuation", "Fix spelling, grammar and punctuation only. Change nothing else.", vec![]),
        t("Bullet points", "Turn it into a list", "Turn the text into a short bulleted list, one idea per line, starting each line with \"- \".", vec![]),
        t("Friendly email", "A warm, clear email", "Rewrite the text as a short, friendly email with a greeting and a sign-off line. Keep every fact.", vec![]),
        t("Translate to English", "Any language to English", "Translate the text into natural English. Keep names and numbers.", vec![]),
    ]
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Store {
    pub settings: Settings,
    pub history: Vec<Entry>,
    pub dictionary: Vec<String>,
    pub snippets: Vec<Snippet>,
    pub replacements: Vec<Replacement>,
    /// Words and phrases never typed.
    pub filters: Vec<String>,
    pub transforms: Vec<Transform>,
    pub notes: Vec<Note>,
    /// What the assistant remembers (only things the person asked it to).
    pub memories: Vec<String>,
    pub reminders: Vec<Reminder>,
    /// The data file is encrypted with a password and hasn't been unlocked yet: nothing may be saved.
    #[serde(skip)]
    pub locked: bool,
    /// The password the file is encrypted with (kept only in memory).
    #[serde(skip)]
    pub password: Option<String>,
}

/// When the data file was last written by this program (to notice changes made elsewhere,
/// e.g. an AI app adding a vocabulary word through QuietFlow's MCP server).
static KNOWN_MTIME: std::sync::Mutex<Option<std::time::SystemTime>> = std::sync::Mutex::new(None);

fn file_mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(data_path()).and_then(|m| m.modified()).ok()
}

/// True when another program (the MCP server) changed the saved data since we last read or wrote it.
pub fn changed_elsewhere() -> bool {
    let cur = file_mtime();
    cur.is_some() && cur != *KNOWN_MTIME.lock().unwrap()
}

pub fn data_path() -> PathBuf {
    // QUIETFLOW_DATA points at another data file (used by `--demo`, so screenshots for the README
    // never show the person's own dictations).
    if let Some(p) = std::env::var_os("QUIETFLOW_DATA") {
        return PathBuf::from(p);
    }
    usual_data_path()
}

/// Where the data file is kept when nothing says otherwise.
fn usual_data_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("QuietFlow").join("data.json")
}

/// Demo mode (`--demo`, used for the README's screenshots): made-up data, and nothing on screen
/// that names this computer, such as its microphones or where its programs are.
static DEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_demo(on: bool) {
    DEMO.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_demo() -> bool {
    DEMO.load(std::sync::atomic::Ordering::Relaxed)
}

/// The data file's place as shown on screen. In demo mode this is the usual place, not the
/// throw-away demo file.
pub fn shown_data_path() -> PathBuf {
    if is_demo() {
        usual_data_path()
    } else {
        data_path()
    }
}

/// The QuietFlow data folder (next to data.json).
pub fn data_dir() -> PathBuf {
    data_path().parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

pub fn audio_dir() -> PathBuf {
    data_dir().join("audio")
}

pub fn now() -> i64 {
    chrono::Local::now().timestamp()
}

/// Where each saved API key lives in the system's password store.
fn key_slots(s: &mut Settings) -> Vec<(String, &mut String)> {
    let sp = format!("speech:{}", s.speech.preset);
    let cl = format!("cleanup:{}", s.cleanup.preset);
    vec![(sp, &mut s.speech.api_key), (cl, &mut s.cleanup.api_key), ("web_search".into(), &mut s.web_search_key)]
}

/// Header of an encrypted data file (Windows, encrypted for this account; optionally with a password).
pub const ENC_HEADER: &str = "QUIETFLOW-ENCRYPTED-1\n";
pub const ENC_PW_HEADER: &str = "QUIETFLOW-ENCRYPTED-PW-1\n";

pub enum LoadError {
    /// Needs the password.
    Locked,
}

impl Store {
    /// Made-up sample data for `--demo` (the README's screenshots): fictional dictations from the
    /// last few days, a small vocabulary, two saved phrases, notes and a reminder.
    pub fn demo() -> Self {
        let now = now();
        let h = 3600;
        let e = |ago: i64, app: &str, raw: &str, text: &str, secs: f32, ms: u64| Entry {
            ts: now - ago,
            raw: raw.into(),
            text: text.into(),
            app: app.into(),
            words: text.split_whitespace().count(),
            secs,
            ms,
            speech_ms: ms * 2 / 5,
            polish_ms: ms - ms * 2 / 5,
            mode: "dictate".into(),
            ..Default::default()
        };
        let mut s = Store::default();
        s.settings.settings_version = SETTINGS_VERSION;
        s.settings.onboarded = true;
        s.settings.ai_notice_dismissed = true;
        s.history = vec![
            e(4 * h + 1500, "Notes", "um okay so the grocery list one milk two eggs three bread and four coffee",
              "Grocery list:\n1. Milk\n2. Eggs\n3. Bread\n4. Coffee", 6.1, 1100),
            e(3 * h, "Gmail", "hi sam thanks for sending the draft i'll look it over tonight and get back to you tomorrow morning",
              "Hi Sam,\n\nThanks for sending the draft. I'll look it over tonight and get back to you tomorrow morning.", 7.4, 1400),
            e(2 * h, "Slack", "can we push the stand up to ten thirty no wait eleven i'm running a little late",
              "Can we push the stand-up to 11? I'm running a little late.", 3.9, 900),
            e(40 * 60, "Visual Studio Code", "add a comment that says this retries three times before giving up",
              "// This retries three times before giving up.", 3.2, 800),
            e(10 * 60, "WhatsApp", "on my way see you in ten",
              "On my way, see you in 10!", 1.6, 400),
            e(26 * h, "Microsoft Word", "the results show a clear improvement across all three test groups especially in the second week",
              "The results show a clear improvement across all three test groups, especially in the second week.", 6.8, 1300),
            e(27 * h, "Slack", "quick update the new build is out and the installer works on windows mac and linux",
              "Quick update: the new build is out, and the installer works on Windows, Mac and Linux.", 5.5, 1200),
            e(50 * h, "Notes", "ideas for the weekend hike the ridge trail and try the new bakery",
              "Ideas for the weekend: hike the ridge trail and try the new bakery.", 4.2, 950),
            e(75 * h, "Slack", "sounds good let's ship it on friday",
              "Sounds good, let's ship it on Friday.", 2.0, 600),
        ];
        // Newest first, the order the app keeps.
        s.history.sort_by_key(|x| -x.ts);
        s.dictionary = vec!["QuietFlow".into(), "Ollama".into(), "Kubernetes".into(), "stand-up".into()];
        s.snippets = vec![
            Snippet { cue: "my email".into(), text: "you@example.com".into() },
            Snippet { cue: "sign off".into(), text: "Thanks,\nAlex".into() },
        ];
        s.replacements = vec![Replacement { from: "q flow".into(), to: "QuietFlow".into() }];
        s.transforms = builtin_transforms();
        s.settings.transforms_seeded = true;
        s.notes = vec![
            Note { id: now - 5000, title: "Garden plan".into(), text: "Jobs for the garden this spring.\n- Move the tomatoes to the sunny side\n- Mend the gate latch\n- Order seeds for the herb bed".into(), ts: now - 5000, pinned: true },
            Note { id: now - 90000, title: "Shopping list".into(), text: "- [ ] Milk\n- [x] Eggs\n- [ ] Coffee".into(), ts: now - 90000, pinned: false },
        ];
        s.reminders = vec![Reminder { id: now, text: "Call the dentist".into(), due: now + 3 * h, kind: "reminder".into(), done: false, notified: false }];
        s
    }

    /// Read the data file. A file encrypted with a password gives an empty, locked store until
    /// `unlock` is called with the password.
    pub fn load() -> Self {
        let raw = std::fs::read(data_path()).unwrap_or_default();
        let mut s: Store = match Self::decode(&raw, None) {
            Ok(s) => s,
            Err(LoadError::Locked) => {
                *KNOWN_MTIME.lock().unwrap() = file_mtime();
                return Store { locked: true, ..Default::default() };
            }
        };
        s.after_load();
        *KNOWN_MTIME.lock().unwrap() = file_mtime();
        s
    }

    /// Unlock a password-encrypted data file.
    pub fn unlock(password: &str) -> Result<Self, String> {
        let raw = std::fs::read(data_path()).map_err(|e| e.to_string())?;
        match Self::decode(&raw, Some(password)) {
            Ok(mut s) => {
                s.password = Some(password.to_string());
                s.after_load();
                *KNOWN_MTIME.lock().unwrap() = file_mtime();
                Ok(s)
            }
            Err(LoadError::Locked) => Err("That password didn't open your QuietFlow data.".into()),
        }
    }

    pub fn is_password_file() -> bool {
        std::fs::read(data_path()).map(|b| b.starts_with(ENC_PW_HEADER.as_bytes())).unwrap_or(false)
    }

    fn decode(raw: &[u8], password: Option<&str>) -> Result<Store, LoadError> {
        if raw.is_empty() {
            return Ok(Store::default());
        }
        let json: Vec<u8> = if let Some(rest) = raw.strip_prefix(ENC_PW_HEADER.as_bytes()) {
            let Some(pw) = password else { return Err(LoadError::Locked) };
            crate::secure::unprotect(rest, Some(pw)).map_err(|_| LoadError::Locked)?
        } else if let Some(rest) = raw.strip_prefix(ENC_HEADER.as_bytes()) {
            crate::secure::unprotect(rest, None).unwrap_or_default()
        } else {
            raw.to_vec()
        };
        Ok(serde_json::from_slice(&json).unwrap_or_default())
    }

    fn after_load(&mut self) {
        let s = self;
        while s.settings.tones.len() < 4 {
            s.settings.tones.push(DEFAULT_TONE.into());
        }
        known_choices(&mut s.settings);
        while s.settings.custom_styles.len() < 4 {
            s.settings.custom_styles.push(String::new());
        }
        if s.settings.settings_version < SETTINGS_VERSION {
            // Older versions only offered API keys and servers. Move choices that can't work yet
            // (no key, or the default local server) to the new options that need no key.
            if s.settings.settings_version < 2 {
                let d = Settings::default();
                let sp = &s.settings.speech;
                if sp.preset == "local" || crate::providers::missing_key(sp) {
                    s.settings.speech = d.speech.clone();
                }
                if crate::providers::missing_key(&s.settings.cleanup) {
                    s.settings.cleanup = d.cleanup.clone();
                }
            }
            // Version 3: the hold-to-talk keys are also kept as a key list, and people who already
            // use QuietFlow skip the first-start guide.
            if s.settings.settings_version < 3 {
                s.settings.onboarded = !s.history.is_empty() || s.settings.ai_auto_checked;
            }
            // Version 4: hands-free has a shortcut of its own. People who never gave it one get
            // the usual keys.
            if s.settings.settings_version < 4 && s.settings.handsfree_keys.is_empty() {
                s.settings.handsfree_keys = Settings::default().handsfree_keys;
            }
            s.settings.settings_version = SETTINGS_VERSION;
        }
        // A talk-key choice this version doesn't offer: keep the keys the person has.
        known_talk_keys(&mut s.settings);
        if !s.settings.transforms_seeded {
            if s.transforms.is_empty() {
                s.transforms = builtin_transforms();
            }
            s.settings.transforms_seeded = true;
        }
        if s.settings.api_token.is_empty() {
            s.settings.api_token = random_token();
        }
        // API keys kept in the system's password store come back into memory here.
        if s.settings.use_keychain {
            for (slot, key) in key_slots(&mut s.settings) {
                if key.is_empty() {
                    if let Some(v) = crate::keystore::get(&slot) {
                        *key = v;
                    }
                }
            }
        }
        // Lockdown set by the organisation (policy) always applies.
        if crate::system::policy().lockdown {
            s.settings.lockdown = true;
        }
    }

    /// The key saved for a service preset (from the password store), used when switching presets.
    pub fn key_for(slot_kind: &str, preset: &str) -> String {
        crate::keystore::get(&format!("{slot_kind}:{preset}")).unwrap_or_default()
    }

    /// Drop history and saved audio past the retention rules and the audio budget.
    pub fn prune(&mut self) {
        let st = &self.settings;
        let now = now();
        if st.retention_days > 0 {
            let cutoff = now - st.retention_days as i64 * 86400;
            self.history.retain(|e| e.ts >= cutoff);
        }
        if st.retention_count > 0 && self.history.len() > st.retention_count as usize {
            self.history.truncate(st.retention_count as usize);
        }
        // Audio: older than audio_days, or past the budget (oldest first), or turned off.
        let dir = audio_dir();
        let mut keep_bytes: u64 = 0;
        let budget = st.audio_budget_mb as u64 * 1_048_576;
        let audio_cutoff = if st.audio_days > 0 { now - st.audio_days as i64 * 86400 } else { i64::MIN };
        for e in self.history.iter_mut() {
            if e.audio.is_empty() {
                continue;
            }
            let p = dir.join(&e.audio);
            let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            let over = !st.keep_audio || e.ts < audio_cutoff || (budget > 0 && keep_bytes + size > budget);
            if over || size == 0 {
                let _ = std::fs::remove_file(&p);
                e.audio.clear();
            } else {
                keep_bytes += size;
            }
        }
        // Audio files no entry points at any more (deleted entries).
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let used: std::collections::HashSet<String> = self.history.iter().map(|e| e.audio.clone()).collect();
            for f in rd.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if name.ends_with(".wav") && !used.contains(&name) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
    }

    pub fn save(&self) {
        if self.locked {
            return; // never overwrite data that hasn't been unlocked
        }
        let path = data_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut copy = self.clone();
        if !copy.settings.save_history {
            copy.history.clear();
        }
        // API keys go to the system's password store; the file keeps none.
        if copy.settings.use_keychain && crate::keystore::available() {
            for (slot, key) in key_slots(&mut copy.settings) {
                if !key.is_empty() && crate::keystore::set(&slot, key) {
                    key.clear();
                }
            }
        }
        let Ok(text) = serde_json::to_vec_pretty(&copy) else { return };
        let bytes: Vec<u8> = if copy.settings.encrypt_history && crate::secure::available() {
            let pw = self.password.as_deref();
            match crate::secure::protect(&text, pw) {
                Ok(enc) => {
                    let mut v = if pw.is_some() { ENC_PW_HEADER.as_bytes().to_vec() } else { ENC_HEADER.as_bytes().to_vec() };
                    v.extend_from_slice(&enc);
                    v
                }
                Err(_) => text,
            }
        } else {
            text
        };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
        *KNOWN_MTIME.lock().unwrap() = file_mtime();
    }
}

/// A tone or cleanup level this version doesn't have becomes the default one. In a rule for one
/// app, a blank choice stays blank (it means "use the normal setting").
fn known_choices(st: &mut Settings) {
    let tone_ok = |t: &str| TONES.iter().any(|known| known.0 == t);
    let level_ok = |l: &str| LEVELS.iter().any(|known| known.0 == l);
    for t in st.tones.iter_mut() {
        if !tone_ok(t) {
            *t = DEFAULT_TONE.into();
        }
    }
    if !level_ok(&st.level) {
        st.level = DEFAULT_LEVEL.into();
    }
    for r in st.app_rules.iter_mut() {
        if !r.tone.is_empty() && !tone_ok(&r.tone) {
            r.tone = DEFAULT_TONE.into();
        }
        if !r.level.is_empty() && !level_ok(&r.level) {
            r.level = DEFAULT_LEVEL.into();
        }
    }
}

/// The talk keys are a choice from `hotkey::combos()` or the person's own keys. A saved choice
/// that isn't in that list becomes "their own keys" when the file holds keys, and the usual choice
/// when it holds none.
fn known_talk_keys(st: &mut Settings) {
    use crate::hotkey::{combos, CUSTOM_COMBO, DEFAULT_COMBO};
    if st.ptt_combo != CUSTOM_COMBO && !combos().iter().any(|c| c.0 == st.ptt_combo) {
        st.ptt_combo = if st.ptt_keys.is_empty() { DEFAULT_COMBO } else { CUSTOM_COMBO };
    }
}

/// A random token (hex), for the local API and paired computers.
pub fn random_token() -> String {
    let mut b = [0u8; 24];
    // No random numbers from the system: no token. An empty token is never accepted, so the API
    // stays closed instead of becoming guessable.
    if getrandom::getrandom(&mut b).is_err() {
        return String::new();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_this_version_does_not_have_become_the_default() {
        let mut st = Settings::default();
        assert_eq!(st.level, DEFAULT_LEVEL);
        assert!(LEVELS.iter().any(|l| l.0 == DEFAULT_LEVEL) && TONES.iter().any(|t| t.0 == DEFAULT_TONE));
        st.level = "strongest".into();
        st.tones = vec!["texting".into(), "breezy".into(), DEFAULT_TONE.into(), DEFAULT_TONE.into()];
        st.app_rules = vec![
            AppRule { matches: "slack".into(), level: "strongest".into(), tone: "breezy".into(), ..Default::default() },
            AppRule { matches: "mail".into(), level: "tidy".into(), ..Default::default() },
        ];
        known_choices(&mut st);
        assert_eq!(st.level, DEFAULT_LEVEL);
        assert_eq!(st.tones, vec!["texting", DEFAULT_TONE, DEFAULT_TONE, DEFAULT_TONE]);
        assert_eq!((st.app_rules[0].level.as_str(), st.app_rules[0].tone.as_str()), (DEFAULT_LEVEL, DEFAULT_TONE));
        assert_eq!((st.app_rules[1].level.as_str(), st.app_rules[1].tone.as_str()), ("tidy", ""));
    }

    #[test]
    fn built_in_rewrites_start_without_keys() {
        let names: Vec<String> = builtin_transforms().into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["Shorter", "Fix grammar only", "Bullet points", "Friendly email", "Translate to English"]);
        assert!(builtin_transforms().iter().all(|t| t.keys.is_empty() && t.builtin));
    }

    #[test]
    fn a_talk_key_choice_this_version_does_not_offer_keeps_the_keys() {
        use crate::hotkey::{combos, ptt_keys, CUSTOM_COMBO, DEFAULT_COMBO};
        // A choice that is no longer offered, with its keys in the file: the keys stay.
        let mut st = Settings { ptt_combo: 200, ptt_keys: vec![vk::CTRL, vk::ALT], ..Default::default() };
        known_talk_keys(&mut st);
        assert_eq!(st.ptt_combo, CUSTOM_COMBO);
        assert_eq!(ptt_keys(&st), vec![vk::CTRL, vk::ALT]);
        // No keys in the file: the usual choice.
        let mut st = Settings { ptt_combo: 201, ptt_keys: vec![], ..Default::default() };
        known_talk_keys(&mut st);
        assert_eq!(st.ptt_combo, DEFAULT_COMBO);
        // A choice this version offers, and the person's own keys, are left alone.
        for combo in [combos().last().unwrap().0, CUSTOM_COMBO] {
            let mut st = Settings { ptt_combo: combo, ..Default::default() };
            known_talk_keys(&mut st);
            assert_eq!(st.ptt_combo, combo);
        }

        // A file from an earlier settings version: hands-free gets its shortcut once.
        let mut s = Store::default();
        s.settings.use_keychain = false; // nothing is read from the system's password store
        s.settings.settings_version = 2;
        s.settings.handsfree_keys = vec![];
        s.after_load();
        assert_eq!(s.settings.handsfree_keys, Settings::default().handsfree_keys);
        assert_eq!(s.settings.settings_version, SETTINGS_VERSION);
        s.settings.handsfree_keys.clear();
        s.after_load();
        assert!(s.settings.handsfree_keys.is_empty(), "cleared by the person, it stays cleared");
    }

    #[test]
    fn default_shortcuts_are_named_and_do_not_clash() {
        use crate::hotkey::{check_chord, chord_name, ptt_keys};
        let st = Settings::default();
        let (ask, voice_edit, hands_free) = if cfg!(target_os = "macos") {
            ("Ctrl + Option + Shift", "Ctrl + Cmd + Option", "Cmd + Shift + Space")
        } else if cfg!(target_os = "linux") {
            ("Super + Shift + A", "Super + Alt + Shift", "Ctrl + Alt + Space")
        } else {
            ("Win + Shift + A", "Win + Alt + Shift", "Ctrl + Alt + Space")
        };
        assert_eq!(chord_name(&st.ask_keys), ask);
        assert_eq!(chord_name(&st.command_keys), voice_edit);
        assert_eq!(chord_name(&st.handsfree_keys), hands_free);
        let all = [("talk", ptt_keys(&st)), ("Voice edit", st.command_keys.clone()), ("Ask", st.ask_keys.clone()), ("hands-free", st.handsfree_keys.clone())];
        for (i, (name, keys)) in all.iter().enumerate() {
            let others: Vec<(String, Vec<i32>)> = all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, (n, k))| (n.to_string(), k.clone())).collect();
            assert!(check_chord(keys, &others).is_ok(), "{name}");
        }
    }
}
