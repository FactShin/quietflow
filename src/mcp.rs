//! QuietFlow as an MCP server (`quietflow --mcp`, standard input/output, JSON-RPC 2.0), so AI apps
//! such as Claude Code, Claude Desktop, ChatGPT/Codex, Cursor and OpenClaw can read your
//! dictations and meeting notes, ask you something and hear your spoken answer (`listen`),
//! transcribe files (text or SRT/VTT captions), read text aloud, manage your vocabulary, saved
//! phrases and notes, and clean up text with your chosen AI. Editing history or settings is only allowed
//! when you turn it on. Every call is written to the content-free access log.
//! Also the one-click "Connect" helpers used by Settings (MCP, the Claude Code hook and skill).

use crate::store::{Note, Snippet, Store};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

pub const PROTOCOL_VERSION: &str = "2025-06-18";

fn tools() -> Value {
    // The level and tone ids come from store.rs, so these lists always match what the app offers.
    let levels: Vec<&str> = crate::store::LEVELS.iter().map(|l| l.0).collect();
    let tones: Vec<&str> = crate::store::TONES.iter().map(|t| t.0).collect();
    // Cleaning up always changes something, so the first level ("as spoken") isn't offered there.
    let cleanup_levels: Vec<&str> = levels.iter().skip(1).copied().collect();
    let change_setting = format!(
        "Change one of the user's chosen settings (only when allowed in QuietFlow): cleanup_level ({}), tone ({}, for \
         every group of apps), speech_language (a code like en, or empty to detect), output_language (a language \
         name, or empty), cleanup (on/off).",
        levels.join("/"),
        tones.join("/")
    );
    json!([
        {"name": "recent_dictations", "description": "The most recent things the user dictated with QuietFlow (newest first), with time and app.",
         "inputSchema": {"type": "object", "properties": {"limit": {"type": "integer", "description": "How many (default 20, max 200)"}}}},
        {"name": "search_dictations", "description": "Search everything the user has dictated for words or phrases.",
         "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "integer", "description": "Max results (default 20)"}}, "required": ["query"]}},
        {"name": "latest_dictation", "description": "The text of the user's most recent dictation.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "dictation_stats", "description": "Words dictated this week and in total, number of dictations, speaking speed.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "listen", "description": "Ask the user something and get their spoken answer: QuietFlow plays a short sound, records the microphone until the user stops talking (or max_seconds), and returns what they said as text. Tell the user what you're asking first.",
         "inputSchema": {"type": "object", "properties": {"max_seconds": {"type": "integer", "description": "Longest recording (default 30, max 120)"}}}},
        {"name": "transcribe_file", "description": "Transcribe an audio or video file on this computer to text, or to SRT / VTT captions with timings.",
         "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "format": {"type": "string", "enum": ["text", "srt", "vtt", "json"]}}, "required": ["path"]}},
        {"name": "speak", "description": "Read text aloud to the user with the computer's voice (for example a summary when a task is finished).",
         "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}},
        {"name": "list_meetings", "description": "Meetings recorded with QuietFlow (newest first): id, title, date, length.",
         "inputSchema": {"type": "object", "properties": {"limit": {"type": "integer"}}}},
        {"name": "meeting_notes", "description": "One meeting's notes (summary, decisions, next steps) and, optionally, its full transcript.",
         "inputSchema": {"type": "object", "properties": {"id": {"type": "string", "description": "A meeting id, or \"latest\""}, "transcript": {"type": "boolean"}}, "required": ["id"]}},
        {"name": "search_meetings", "description": "Search meeting transcripts and notes for words; returns matching lines with times.",
         "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}},
        {"name": "list_notes", "description": "The notes in the user's Notepad.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "add_note", "description": "Add a note to the user's Notepad.",
         "inputSchema": {"type": "object", "properties": {"title": {"type": "string"}, "text": {"type": "string"}}, "required": ["text"]}},
        {"name": "list_vocabulary", "description": "The user's Vocabulary: words and names QuietFlow always writes a certain way.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "add_vocabulary_word", "description": "Add a word, name or term to the user's Vocabulary, so QuietFlow always writes it this way.",
         "inputSchema": {"type": "object", "properties": {"word": {"type": "string"}}, "required": ["word"]}},
        {"name": "list_saved_phrases", "description": "The user's saved phrases: spoken cues and the text QuietFlow types for each.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "add_saved_phrase", "description": "Add a saved phrase: when the user says the cue, QuietFlow types the text.",
         "inputSchema": {"type": "object", "properties": {"cue": {"type": "string"}, "text": {"type": "string"}}, "required": ["cue", "text"]}},
        {"name": "clean_up_text", "description": "Clean up rough or spoken text (punctuation, filler words, grammar, lists) using the AI the user chose in QuietFlow.",
         "inputSchema": {"type": "object", "properties": {
            "text": {"type": "string"},
            "level": {"type": "string", "enum": cleanup_levels},
            "tone": {"type": "string", "enum": tones}
         }, "required": ["text"]}},
        {"name": "update_dictation", "description": "Change the text of a past dictation (only when the user allowed AI apps to edit in QuietFlow's settings).",
         "inputSchema": {"type": "object", "properties": {"time": {"type": "string", "description": "The dictation's time as listed (YYYY-MM-DD HH:MM)"}, "text": {"type": "string"}}, "required": ["time", "text"]}},
        {"name": "change_setting", "description": change_setting,
         "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}, "value": {"type": "string"}}, "required": ["name", "value"]}}
    ])
}

fn when(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

fn fmt_entry(e: &crate::store::Entry) -> String {
    let app = if e.app.is_empty() { String::new() } else { format!(" · {}", e.app) };
    format!("[{}{app}] {}", when(e.ts), e.text)
}

fn locked_msg(s: &Store) -> Option<String> {
    s.locked.then(|| "QuietFlow's history is locked with a password. Open QuietFlow and unlock it first.".to_string())
}

/// Record from the microphone until the speaker stops (1.5 s of quiet after speech) or `max`.
pub fn listen(max: Duration) -> Result<String, String> {
    let s = Store::load();
    let st = s.settings.clone();
    let mut mics = vec![st.mic.clone()];
    mics.extend(st.mic_order.iter().cloned());
    crate::audio::tone(crate::audio::Tone::Start);
    std::thread::sleep(Duration::from_millis(200));
    let rec = crate::audio::Recorder::start_ranked(&mics)?;
    let t0 = Instant::now();
    let mut voiced = false;
    let mut quiet: Option<Instant> = None;
    while t0.elapsed() < max {
        std::thread::sleep(Duration::from_millis(50));
        let l = rec.level();
        if l > 0.02 {
            voiced = true;
            quiet = None;
        } else if voiced {
            if quiet.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1500) {
                break;
            }
        } else if t0.elapsed() > Duration::from_secs(10) {
            break; // nobody spoke
        }
    }
    let (samples, rate) = rec.stop();
    crate::audio::tone(crate::audio::Tone::Stop);
    let mut pcm = crate::audio::resample_16k(&samples, rate);
    if crate::audio::rms(&pcm) < crate::controller::SILENCE_RMS {
        return Ok("(The user didn't say anything.)".into());
    }
    pcm = crate::audio::trim_silence(&pcm);
    let raw = crate::controller::recognise(&st, &s.dictionary, &pcm)?.0;
    let o = crate::cleanup::Opts { dictionary: &s.dictionary, replacements: &s.replacements, filters: &s.filters, ..Default::default() };
    Ok(crate::prompt::local_format(&crate::cleanup::prepass(&raw, &o).text))
}

fn call(name: &str, args: &Value) -> Result<String, String> {
    let limit = |d: usize| args["limit"].as_u64().map(|n| (n as usize).clamp(1, 200)).unwrap_or(d);
    let write_allowed = || -> Result<Store, String> {
        let s = Store::load();
        if let Some(m) = locked_msg(&s) {
            return Err(m);
        }
        if !s.settings.mcp_write {
            return Err("The user hasn't allowed AI apps to change QuietFlow. They can turn it on in QuietFlow → Settings → Integrations.".into());
        }
        Ok(s)
    };
    crate::system::access("mcp", name);
    match name {
        "recent_dictations" => {
            let s = Store::load();
            if let Some(m) = locked_msg(&s) {
                return Err(m);
            }
            let out: Vec<String> = s.history.iter().filter(|e| !e.dismissed && !e.failed).take(limit(20)).map(fmt_entry).collect();
            Ok(if out.is_empty() { "No dictations yet.".into() } else { out.join("\n\n") })
        }
        "search_dictations" => {
            let q = args["query"].as_str().unwrap_or("").to_lowercase();
            if q.trim().is_empty() {
                return Err("query is required".into());
            }
            let s = Store::load();
            if let Some(m) = locked_msg(&s) {
                return Err(m);
            }
            let out: Vec<String> = s.history.iter().filter(|e| e.text.to_lowercase().contains(&q)).take(limit(20)).map(fmt_entry).collect();
            Ok(if out.is_empty() { format!("Nothing found for \"{q}\".") } else { out.join("\n\n") })
        }
        "latest_dictation" => {
            let s = Store::load();
            if let Some(m) = locked_msg(&s) {
                return Err(m);
            }
            Ok(s.history.iter().find(|e| !e.dismissed && !e.failed).map(|e| e.text.clone()).unwrap_or_else(|| "No dictations yet.".into()))
        }
        "dictation_stats" => {
            let s = Store::load();
            let total: usize = s.history.iter().map(|e| e.words).sum();
            let secs: f32 = s.history.iter().map(|e| e.secs).sum();
            let week_start = {
                use chrono::Datelike;
                let now = chrono::Local::now();
                now.date_naive() - chrono::Duration::days(now.weekday().num_days_from_monday() as i64)
            };
            let week: usize = s
                .history
                .iter()
                .filter(|e| chrono::DateTime::from_timestamp(e.ts, 0).map(|d| d.with_timezone(&chrono::Local).date_naive() >= week_start).unwrap_or(false))
                .map(|e| e.words)
                .sum();
            let wpm = if secs > 1.0 { (total as f32 / (secs / 60.0)).round() as usize } else { 0 };
            Ok(format!("Words this week: {week}\nWords in total: {total}\nDictations: {}\nSpeaking speed: {wpm} words per minute", s.history.len()))
        }
        "listen" => {
            let max = args["max_seconds"].as_u64().unwrap_or(30).clamp(3, 120);
            listen(Duration::from_secs(max))
        }
        "transcribe_file" => {
            let p = PathBuf::from(args["path"].as_str().unwrap_or(""));
            if !p.is_file() {
                return Err("That file doesn't exist.".into());
            }
            let format = args["format"].as_str().unwrap_or("text");
            let s = Store::load();
            let st = &s.settings;
            if st.speech.preset == "local_whisper" || format != "text" {
                let o = crate::local_whisper::Opts { language: st.language.clone(), model: st.speech.model.clone(), prompt: s.dictionary.join(", "), ..Default::default() };
                crate::local_whisper::transcribe_file(&p, &o, format)
            } else {
                let wav = crate::local_whisper::to_wav(&p)?;
                let (pcm, rate) = crate::audio::read_wav(&wav)?;
                let _ = std::fs::remove_file(&wav);
                crate::controller::recognise(st, &s.dictionary, &crate::audio::resample_16k(&pcm, rate)).map(|r| r.0)
            }
        }
        "speak" => {
            let t = args["text"].as_str().unwrap_or("");
            crate::assistant::speak(t);
            // Wait while it speaks so the voice isn't cut off when this process ends.
            let t0 = Instant::now();
            while crate::assistant::speaking() && t0.elapsed() < Duration::from_secs(120) {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok("Read aloud.".into())
        }
        "list_meetings" => {
            let out: Vec<String> = crate::meetings::list()
                .iter()
                .take(limit(20))
                .map(|m| format!("{} · {} · {} · {}", m.id, when(m.started), crate::meetings::stamp(m.secs), m.title))
                .collect();
            Ok(if out.is_empty() { "Nothing recorded yet.".into() } else { out.join("\n") })
        }
        "meeting_notes" => {
            let id = args["id"].as_str().unwrap_or("latest");
            let m = if id == "latest" { crate::meetings::list().into_iter().next() } else { id.parse().ok().and_then(crate::meetings::load) };
            let m = m.ok_or("No such meeting.")?;
            let mut out = format!("{}\n{}\n\n{}", m.title, when(m.started), m.summary);
            if args["transcript"].as_bool().unwrap_or(false) {
                out.push_str("\n\nTranscript:\n");
                out.push_str(&crate::meetings::transcript_text(&m.segments));
            }
            Ok(out)
        }
        "search_meetings" => {
            let q = args["query"].as_str().unwrap_or("");
            let found = crate::meetings::search(q);
            Ok(if found.is_empty() {
                format!("Nothing found for \"{q}\".")
            } else {
                found.iter().take(5).map(|(m, lines)| format!("{} ({}):\n{}", m.title, m.id, lines.join("\n"))).collect::<Vec<_>>().join("\n\n")
            })
        }
        "list_notes" => {
            let s = Store::load();
            Ok(if s.notes.is_empty() { "No notes yet.".into() } else { s.notes.iter().map(|n| format!("## {}\n{}", n.title, n.text)).collect::<Vec<_>>().join("\n\n") })
        }
        "add_note" => {
            let text = args["text"].as_str().unwrap_or("").to_string();
            if text.trim().is_empty() {
                return Err("text is required".into());
            }
            let mut s = Store::load();
            if let Some(m) = locked_msg(&s) {
                return Err(m);
            }
            let title = args["title"].as_str().map(String::from).unwrap_or_else(|| text.lines().next().unwrap_or("").chars().take(48).collect());
            let ts = crate::store::now();
            s.notes.insert(0, Note { id: ts, title: title.clone(), text, ts, pinned: false });
            s.save();
            Ok(format!("Added the note \"{title}\" to the Notepad."))
        }
        "list_vocabulary" => {
            let s = Store::load();
            let mut out: Vec<String> = s.dictionary.clone();
            out.extend(s.replacements.iter().map(|r| format!("\"{}\" → {}", r.from, r.to)));
            Ok(if out.is_empty() { "The vocabulary is empty.".into() } else { out.join("\n") })
        }
        "add_vocabulary_word" => {
            let w = args["word"].as_str().unwrap_or("").trim().to_string();
            if w.is_empty() {
                return Err("word is required".into());
            }
            let mut s = Store::load();
            if let Some(m) = locked_msg(&s) {
                return Err(m);
            }
            if !s.dictionary.contains(&w) {
                s.dictionary.push(w.clone());
                s.save();
            }
            Ok(format!("Added \"{w}\" to the QuietFlow vocabulary."))
        }
        "list_saved_phrases" => {
            let s = Store::load();
            Ok(if s.snippets.is_empty() {
                "No saved phrases yet.".into()
            } else {
                s.snippets.iter().map(|x| format!("\"{}\" → {}", x.cue, x.text)).collect::<Vec<_>>().join("\n")
            })
        }
        "add_saved_phrase" => {
            let cue = args["cue"].as_str().unwrap_or("").trim().to_string();
            let text = args["text"].as_str().unwrap_or("").to_string();
            if cue.is_empty() || text.trim().is_empty() {
                return Err("cue and text are required".into());
            }
            let mut s = Store::load();
            if let Some(m) = locked_msg(&s) {
                return Err(m);
            }
            s.snippets.push(Snippet { cue: cue.clone(), text });
            s.save();
            Ok(format!("Added the saved phrase \"{cue}\"."))
        }
        "clean_up_text" => {
            let text = args["text"].as_str().unwrap_or("");
            if text.trim().is_empty() {
                return Err("text is required".into());
            }
            let s = Store::load();
            // A level or tone that isn't on offer falls back to the user's own level and the default tone.
            let level = args["level"].as_str().filter(|l| crate::store::LEVELS.iter().any(|k| k.0 == *l)).unwrap_or(&s.settings.level).to_string();
            let tone = args["tone"].as_str().filter(|t| crate::store::TONES.iter().any(|k| k.0 == *t)).unwrap_or(crate::store::DEFAULT_TONE).to_string();
            let o = crate::cleanup::Opts { dictionary: &s.dictionary, replacements: &s.replacements, filters: &s.filters, ..Default::default() };
            let prepped = crate::cleanup::prepass(text, &o).text;
            if s.settings.cleanup.preset == "off" {
                return Ok(crate::prompt::local_format(&prepped));
            }
            let sys = crate::prompt::system(&level, &tone, &s.dictionary, &s.snippets, "");
            let out = crate::providers::chat(&s.settings.cleanup, &sys, &crate::prompt::user(&prepped), &s.settings.speed)?;
            let out = crate::prompt::tidy(&out);
            if crate::cleanup::guard(&prepped, &out, &level, &s.dictionary).is_err() {
                return Ok(crate::prompt::local_format(&prepped));
            }
            Ok(crate::prompt::apply_snippets(&crate::cleanup::finish(&out, &o), &s.snippets))
        }
        "update_dictation" => {
            let mut s = write_allowed()?;
            let t = args["time"].as_str().unwrap_or("");
            let text = args["text"].as_str().unwrap_or("").to_string();
            let e = s.history.iter_mut().find(|e| when(e.ts) == t).ok_or("No dictation at that time.")?;
            e.text = text;
            e.words = crate::store::word_count(&e.text);
            s.save();
            Ok("Updated.".into())
        }
        "change_setting" => {
            let mut s = write_allowed()?;
            let v = args["value"].as_str().unwrap_or("").trim().to_string();
            match args["name"].as_str().unwrap_or("") {
                "cleanup_level" if crate::store::LEVELS.iter().any(|l| l.0 == v) => s.settings.level = v.clone(),
                "tone" if crate::store::TONES.iter().any(|t| t.0 == v) => s.settings.tones = vec![v.clone(); 4],
                "speech_language" => s.settings.language = v.clone(),
                "output_language" => s.settings.output_language = v.clone(),
                "cleanup" if v == "off" || v == "on" => s.settings.level = if v == "off" { "verbatim".into() } else { crate::store::DEFAULT_LEVEL.into() },
                other => return Err(format!("{other} can't be changed this way (or the value isn't allowed).")),
            }
            s.save();
            Ok(format!("Changed to {v}."))
        }
        other => Err(format!("Unknown tool {other}")),
    }
}

/// Answer one JSON-RPC message; None for notifications.
pub fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => Ok(json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "quietflow", "title": "QuietFlow", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "QuietFlow is the user's voice dictation app. Use these tools to read what they dictated and their \
                             meeting notes, ask them something and get a spoken answer (listen), read text aloud (speak), \
                             transcribe files, manage their vocabulary, saved phrases and notes, or clean up text with their chosen AI."
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = msg["params"].get("arguments").cloned().unwrap_or(json!({}));
            Ok(match call(name, &args) {
                Ok(text) => json!({"content": [{"type": "text", "text": text}], "isError": false}),
                Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
            })
        }
        m if m.starts_with("notifications/") => return None,
        _ => Err((-32601, format!("Method not found: {method}"))),
    };
    let id = id?; // requests without an id are notifications
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    })
}

/// Run as an MCP server until the client closes the connection.
pub fn serve() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let out: Vec<Value> = batch.iter().filter_map(handle).collect();
                if out.is_empty() {
                    None
                } else {
                    Some(Value::Array(out))
                }
            }
            Ok(msg) => handle(&msg),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}})),
        };
        if let Some(r) = reply {
            let _ = writeln!(stdout, "{r}");
            let _ = stdout.flush();
        }
    }
}

// ---------- One-click connections ----------

/// AI apps QuietFlow can connect to: (id, label, how).
pub const CLIENTS: &[(&str, &str, &str)] = &[
    ("claude_code", "Claude Code", "adds QuietFlow with `claude mcp add` and installs a QuietFlow skill"),
    ("claude_hook", "Claude Code: when it finishes", "adds a hook so QuietFlow tells you (and can read aloud) Claude's reply when it finishes"),
    ("claude_desktop", "Claude Desktop", "adds QuietFlow to Claude Desktop's settings file (restart Claude after)"),
    ("codex", "ChatGPT / Codex", "adds QuietFlow with `codex mcp add`"),
    ("cursor", "Cursor", "adds QuietFlow to ~/.cursor/mcp.json"),
    ("openclaw", "OpenClaw", "adds QuietFlow with `openclaw mcp add`"),
];

fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "quietflow".into())
}

/// The settings block other MCP apps need.
pub fn config_json() -> String {
    serde_json::to_string_pretty(&json!({"mcpServers": {"quietflow": {"command": exe(), "args": ["--mcp"]}}})).unwrap_or_default()
}

fn claude_desktop_config() -> PathBuf {
    if cfg!(target_os = "macos") {
        dirs::home_dir().unwrap_or_default().join("Library/Application Support/Claude/claude_desktop_config.json")
    } else {
        dirs::config_dir().unwrap_or_default().join("Claude").join("claude_desktop_config.json")
    }
}

/// Another app's settings file as JSON. A missing or empty file is an empty object. A file that
/// exists but can't be understood is an error, so it is never overwritten.
fn read_json(path: &PathBuf) -> Result<Value, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(e) => return Err(format!("Couldn't read {}: {e}", path.display())),
    };
    parse_settings(&text).ok_or_else(|| {
        format!(
            "{} isn't in a form QuietFlow understands, so it was left untouched. Use “Copy settings” and add QuietFlow there by hand.",
            path.display()
        )
    })
}

/// The settings text as a JSON object (a leading byte-order mark is fine); None when it isn't one.
fn parse_settings(text: &str) -> Option<Value> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Some(json!({}));
    }
    serde_json::from_str::<Value>(text).ok().filter(|v| v.is_object())
}

fn write_json(path: &PathBuf, v: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if path.is_file() {
        let _ = std::fs::copy(path, path.with_extension("json.bak"));
    }
    std::fs::write(path, serde_json::to_string_pretty(v).unwrap_or_default()).map_err(|e| e.to_string())
}

fn merge_json_config(path: &PathBuf) -> Result<String, String> {
    let mut v = read_json(path)?;
    if !v["mcpServers"].is_object() {
        v["mcpServers"] = json!({});
    }
    v["mcpServers"]["quietflow"] = json!({"command": exe(), "args": ["--mcp"]});
    write_json(path, &v)?;
    Ok(format!("Connected. Saved in {}", path.display()))
}

fn run_cli(program: &str, args: &[String]) -> Result<String, String> {
    let exe = crate::cli::find_program(program, "").ok_or_else(|| format!("{program} isn't installed on this computer."))?;
    let mut c = Command::new(exe);
    c.args(args);
    match crate::cli::run(c, "") {
        Ok(_) => Ok("Connected.".into()),
        Err(e) if e.to_lowercase().contains("already exists") => Ok("Already connected.".into()),
        Err(e) => Err(e),
    }
}

/// A Claude Code skill describing QuietFlow's tools.
fn install_skill() -> Result<(), String> {
    let dir = dirs::home_dir().unwrap_or_default().join(".claude").join("skills").join("quietflow");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let skill = "---\nname: quietflow\ndescription: Talk with the user by voice and use their dictation history and meeting notes through QuietFlow's MCP tools.\n---\n\n\
# QuietFlow\n\nQuietFlow is the user's dictation app, connected as the `quietflow` MCP server.\n\n\
- To ask the user something and hear the answer, say the question in your reply, then call `listen`.\n\
- When a long task finishes, call `speak` with a one-sentence summary if the user likes being told aloud.\n\
- `recent_dictations` / `search_dictations` find what they said; `list_meetings`, `meeting_notes` and `search_meetings` read their meeting notes.\n\
- `transcribe_file` turns audio or video files into text or SRT/VTT captions.\n\
- `add_vocabulary_word` teaches QuietFlow names and terms; `add_note` saves to their Notepad.\n";
    std::fs::write(dir.join("SKILL.md"), skill).map_err(|e| e.to_string())
}

/// Claude Code's Stop hook: QuietFlow is told when Claude finishes.
fn add_claude_hook() -> Result<String, String> {
    let path = dirs::home_dir().unwrap_or_default().join(".claude").join("settings.json");
    let mut v = read_json(&path)?;
    let cmd = format!("\"{}\" --agent-done", exe());
    let stop = v["hooks"]["Stop"].as_array().cloned().unwrap_or_default();
    let present = stop.iter().any(|h| h.to_string().contains("--agent-done"));
    if !present {
        let mut list = stop;
        list.push(json!({"hooks": [{"type": "command", "command": cmd}]}));
        if !v["hooks"].is_object() {
            v["hooks"] = json!({});
        }
        v["hooks"]["Stop"] = Value::Array(list);
        write_json(&path, &v)?;
    }
    Ok(if present { "Already connected.".into() } else { format!("Connected. Saved in {}", path.display()) })
}

/// Connect QuietFlow to one AI app.
pub fn connect(client: &str) -> Result<String, String> {
    let me = exe();
    let me = me.as_str();
    match client {
        "claude_code" => {
            let r = run_cli("claude", &["mcp", "add", "--scope", "user", "quietflow", "--", me, "--mcp"].map(String::from));
            let _ = install_skill();
            r.map(|m| format!("{m} The QuietFlow skill is installed too."))
        }
        "claude_hook" => add_claude_hook(),
        "codex" => run_cli("codex", &["mcp", "add", "quietflow", "--", me, "--mcp"].map(String::from)),
        "openclaw" => run_cli("openclaw", &["mcp", "add", "quietflow", "--command", me, "--arg=--mcp"].map(String::from)),
        "claude_desktop" => merge_json_config(&claude_desktop_config()),
        "cursor" => merge_json_config(&dirs::home_dir().unwrap_or_default().join(".cursor").join("mcp.json")),
        other => Err(format!("Unknown app {other}")),
    }
}

/// `quietflow --agent-done`: Claude Code's Stop hook sends its transcript path on standard input;
/// the last reply's first sentences go to QuietFlow's inbox (the app shows them, and reads them
/// aloud when "read answers aloud" is on).
pub fn agent_done() {
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let v: Value = serde_json::from_str(&input).unwrap_or_default();
    let path = v["transcript_path"].as_str().unwrap_or("");
    let mut last = String::new();
    if let Ok(t) = std::fs::read_to_string(path) {
        for line in t.lines() {
            let e: Value = serde_json::from_str(line).unwrap_or_default();
            if e["type"] == "assistant" {
                let text: String = e["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|c| c["type"] == "text")
                    .filter_map(|c| c["text"].as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !text.trim().is_empty() {
                    last = text;
                }
            }
        }
    }
    let summary: String = {
        let mut s = String::new();
        for sentence in last.split_inclusive(['.', '!', '?']).take(2) {
            s.push_str(sentence);
        }
        s.trim().chars().take(300).collect()
    };
    let msg = if summary.is_empty() { "Claude Code finished.".to_string() } else { format!("Claude Code finished: {summary}") };
    let inbox = crate::store::data_dir().join("agent-inbox.jsonl");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(inbox) {
        let _ = writeln!(f, "{}", json!({"time": crate::store::now(), "text": msg}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_file_that_cannot_be_understood_is_not_treated_as_empty() {
        assert_eq!(parse_settings(""), Some(json!({})));
        assert_eq!(parse_settings("\u{feff}{\"mcpServers\":{}}"), Some(json!({"mcpServers": {}})));
        assert_eq!(parse_settings("{ // a comment\n}"), None);
        assert_eq!(parse_settings("[1, 2]"), None);
    }

    #[test]
    fn speaks_mcp() {
        let init = handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "quietflow");
        assert!(handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        let list = handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        for n in ["search_dictations", "clean_up_text", "listen", "transcribe_file", "speak", "meeting_notes", "add_note", "change_setting", "list_vocabulary", "add_vocabulary_word", "list_saved_phrases", "add_saved_phrase"] {
            assert!(names.contains(&n), "{n}");
        }
        // The levels and tones a tool offers are the ones the app has.
        let clean = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "clean_up_text").unwrap();
        let offered = |key: &str| -> Vec<String> { clean["inputSchema"]["properties"][key]["enum"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect() };
        assert_eq!(offered("level"), ["tidy", "correct", "tighten", "reword"]);
        assert_eq!(offered("tone"), crate::store::TONES.iter().map(|t| t.0).collect::<Vec<_>>());
        let bad = handle(&json!({"jsonrpc":"2.0","id":3,"method":"nope"})).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
    }
}
