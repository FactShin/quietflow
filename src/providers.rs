//! Talking to speech-to-text and AI services.
//! Speech: any OpenAI-compatible `/audio/transcriptions` endpoint.
//! Cleanup: Anthropic Messages API (Claude) or any OpenAI-compatible `/chat/completions`.

use crate::store::ServiceCfg;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Lockdown mode: only services on this computer (or a paired one) may be used.
static LOCKDOWN: AtomicBool = AtomicBool::new(false);
/// "" or "low"/"medium"/"high": how hard reasoning models think (Settings → AI cleanup).
static REASONING: Mutex<String> = Mutex::new(String::new());

pub fn set_lockdown(on: bool) {
    LOCKDOWN.store(on, Ordering::Relaxed);
}

pub fn set_reasoning(level: &str) {
    if let Ok(mut r) = REASONING.lock() {
        *r = level.to_string();
    }
}

fn blocked(cfg: &ServiceCfg, speech: bool) -> Result<(), String> {
    if LOCKDOWN.load(Ordering::Relaxed) && crate::store::is_cloud(&cfg.preset, speech) {
        return Err("Lockdown mode is on, so only services on this computer can be used. Pick one in Settings, or turn Lockdown off in Settings → Privacy.".into());
    }
    Ok(())
}

/// Models that only accept the default temperature (OpenAI's reasoning models).
fn reasoning_model(model: &str) -> bool {
    let m = model.trim().to_lowercase();
    let m = m.rsplit('/').next().unwrap_or(&m).to_string();
    m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") || m.starts_with("gpt-5") || m.contains("reasoner") || m.contains("-r1")
}

/// One shared connection pool: after the first request the secure connection to a service is
/// reused, instead of being set up again (several network round trips) for every dictation.
fn agent() -> ureq::Agent {
    static SHARED: OnceLock<ureq::Agent> = OnceLock::new();
    SHARED.get_or_init(fresh_agent).clone()
}

fn fresh_agent() -> ureq::Agent {
    #[allow(unused_mut)]
    let mut b = ureq::AgentBuilder::new().timeout(Duration::from_secs(180)).max_idle_connections_per_host(4);
    // Linux uses ureq's built-in rustls; Windows and macOS the system's TLS.
    #[cfg(not(target_os = "linux"))]
    if let Ok(tls) = native_tls::TlsConnector::new() {
        b = b.tls_connector(std::sync::Arc::new(tls));
    }
    b.build()
}

/// Send on the shared pool; when a kept connection turns out to have been closed by the service
/// (it fails at once), send again on a new one.
fn send(req: impl Fn(&ureq::Agent) -> Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, ureq::Error> {
    let t0 = Instant::now();
    match req(&agent()) {
        Err(ureq::Error::Transport(_)) if t0.elapsed() < Duration::from_secs(3) => req(&fresh_agent()),
        r => r,
    }
}

/// Get the AI service ready while the person is still talking:
/// - on this computer (Ollama, LM Studio, llama.cpp…): it reads the instructions now and keeps
///   them, so the real request only has to read the new words;
/// - online: the secure connection is opened now, so the real request skips that step.
pub fn warm(cfg: &ServiceCfg, system: &str, speech: bool) {
    if blocked(cfg, speech).is_err() || cfg.preset == "off" || crate::cli::is_cli(&cfg.preset) || matches!(cfg.preset.as_str(), "local_whisper" | "command") {
        return;
    }
    let local = !speech && crate::local_ai::is_local(&cfg.preset);
    if local && system.is_empty() {
        return;
    }
    let url = if cfg.preset == "anthropic" && base(cfg).is_empty() {
        "https://api.anthropic.com/v1/models".to_string()
    } else if cfg.preset == "remote" {
        return;
    } else if base(cfg).is_empty() {
        return;
    } else if local {
        format!("{}/chat/completions", base(cfg))
    } else {
        format!("{}/models", base(cfg))
    };
    // At most once every 15 s per address (a connection in use stays open anyway).
    static LAST: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let key = format!("{url}|{}", system.len());
        if last.iter().any(|(k, t)| *k == key && t.elapsed() < Duration::from_secs(15)) {
            return;
        }
        last.retain(|(k, t)| *k != key && t.elapsed() < Duration::from_secs(60));
        last.push((key, Instant::now()));
    }
    let (cfg, system) = (cfg.clone(), system.to_string());
    std::thread::spawn(move || {
        if local {
            let Ok(model) = crate::local_ai::resolve_model(&cfg) else { return };
            let body = json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": crate::prompt::user("")}
                ],
                "max_tokens": 1,
                "temperature": 0,
            });
            let key = effective_key(&cfg);
            let _ = send(|a| {
                let mut r = a.post(&url).set("content-type", "application/json");
                if !key.is_empty() {
                    r = r.set("Authorization", &format!("Bearer {key}"));
                }
                r.send_json(body.clone())
            });
        } else {
            // No key is sent: any answer (even "not allowed") leaves the connection open.
            let _ = agent().get(&url).timeout(Duration::from_secs(10)).call();
        }
    });
}

/// How hard a reasoning model thinks: the person's choice, or light thinking unless "Best
/// quality" (a model's default can take several seconds longer for a cleanup).
fn effort_for(cfg: &ServiceCfg, model: &str, speed: &str) -> Option<String> {
    let chosen = REASONING.lock().map(|r| r.clone()).unwrap_or_default();
    if !chosen.is_empty() {
        return Some(chosen);
    }
    let m = model.trim().to_lowercase();
    let openai_family = m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") || m.starts_with("gpt-5");
    if speed != "quality" && openai_family && matches!(cfg.preset.as_str(), "openai" | "custom" | "azure") {
        return Some("low".into());
    }
    None
}

fn key_or_env(key: &str, envs: &[&str]) -> String {
    if !key.trim().is_empty() {
        return key.trim().to_string();
    }
    for e in envs {
        if let Ok(v) = std::env::var(e) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    String::new()
}

/// Cloud services that need a key: (preset, environment variables also read, where to get a key).
pub const KEY_INFO: &[(&str, &[&str], &str)] = &[
    ("openai", &["OPENAI_API_KEY"], "https://platform.openai.com/api-keys"),
    ("anthropic", &["ANTHROPIC_API_KEY"], "https://console.anthropic.com/settings/keys"),
    ("gemini", &["GEMINI_API_KEY", "GOOGLE_API_KEY"], "https://aistudio.google.com/apikey"),
    ("groq", &["GROQ_API_KEY"], "https://console.groq.com/keys"),
    ("cerebras", &["CEREBRAS_API_KEY"], "https://cloud.cerebras.ai"),
    ("openrouter", &["OPENROUTER_API_KEY"], "https://openrouter.ai/keys"),
    ("mistral", &["MISTRAL_API_KEY"], "https://console.mistral.ai/api-keys"),
    ("deepseek", &["DEEPSEEK_API_KEY"], "https://platform.deepseek.com/api_keys"),
    ("xai", &["XAI_API_KEY"], "https://console.x.ai"),
    ("together", &["TOGETHER_API_KEY"], "https://api.together.xyz/settings/api-keys"),
    ("fireworks", &["FIREWORKS_API_KEY"], "https://fireworks.ai/account/api-keys"),
    ("deepinfra", &["DEEPINFRA_API_KEY"], "https://deepinfra.com/dash/api_keys"),
    ("deepgram", &["DEEPGRAM_API_KEY"], "https://console.deepgram.com"),
    ("elevenlabs", &["ELEVENLABS_API_KEY"], "https://elevenlabs.io/app/settings/api-keys"),
];

/// Where to get a key for a cloud preset.
pub fn key_page(preset: &str) -> Option<&'static str> {
    KEY_INFO.iter().find(|k| k.0 == preset).map(|k| k.2)
}

pub fn effective_key(cfg: &ServiceCfg) -> String {
    let envs: &[&str] = KEY_INFO.iter().find(|k| k.0 == cfg.preset).map(|k| k.1).unwrap_or(&[]);
    key_or_env(&cfg.api_key, envs)
}

/// True when a service needs a key and none is set.
pub fn missing_key(cfg: &ServiceCfg) -> bool {
    KEY_INFO.iter().any(|k| k.0 == cfg.preset) && effective_key(cfg).is_empty()
}

fn http_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| {
                    v["error"]["message"]
                        .as_str()
                        .map(String::from)
                        .or_else(|| v["error"].as_str().map(String::from))
                        .or_else(|| v["detail"].as_str().map(String::from))
                })
                .unwrap_or_else(|| body.chars().take(200).collect());
            format!("Error {code}: {msg}")
        }
        ureq::Error::Transport(t) => format!("Couldn't connect: {t}"),
    }
}

fn base(cfg: &ServiceCfg) -> String {
    cfg.base_url.trim().trim_end_matches('/').to_string()
}

/// What still needs doing before a service works, in plain words (None = ready).
pub fn setup_problem(cfg: &ServiceCfg, speech: bool) -> Option<String> {
    let p = cfg.preset.as_str();
    if speech && p == "local_whisper" {
        return (!crate::local_whisper::installed_with(&cfg.model))
            .then(|| "Download the free Whisper speech model in Settings (one time).".to_string());
    }
    if p == "off" {
        return None;
    }
    if speech && p == "remote" && (cfg.base_url.trim().is_empty() || cfg.api_key.trim().is_empty()) {
        return Some("Pair with the other computer in Settings (its address and pairing code).".into());
    }
    if LOCKDOWN.load(Ordering::Relaxed) && crate::store::is_cloud(p, speech) {
        return Some("Lockdown mode allows only services on this computer: pick one in Settings.".into());
    }
    if p == "command" && cfg.base_url.trim().is_empty() {
        return Some("Type the command QuietFlow should run in Settings.".into());
    }
    if let Some(name) = crate::cli::cli_program(p) {
        if crate::cli::find_program(name, &cfg.base_url).is_none() {
            return Some(match name {
                "claude" => "Claude Code isn't installed: install it and sign in once with your Claude account.".into(),
                "codex" => "Codex isn't installed: install it and sign in once with your ChatGPT account.".into(),
                _ => "The Grok app isn't installed: install it and sign in once.".into(),
            });
        }
        return None;
    }
    if missing_key(cfg) {
        return Some("Add an API key in Settings, or pick a subscription or an on-this-PC option.".into());
    }
    if !speech && cfg.preset == "ollama" && (cfg.base_url.contains("127.0.0.1") || cfg.base_url.contains("localhost"))
        && !crate::local_ai::ollama_installed()
    {
        return Some("Ollama isn't installed: press \"Set up free local AI\" in Settings.".into());
    }
    None
}

/// Models the provider offers: (id to use, short description). Asked from the provider itself
/// where it can tell us; built-in lists only where the provider has no way to list them.
pub fn list_models(cfg: &ServiceCfg, speech: bool) -> Result<Vec<(String, String)>, String> {
    let p = cfg.preset.as_str();
    if speech && p == "local_whisper" {
        let mut v: Vec<(String, String)> = crate::local_whisper::MODELS
            .iter()
            .map(|m| {
                let have = if crate::local_whisper::model_installed(m.file) { " · downloaded" } else { "" };
                (m.file.to_string(), format!("{} · {} MB · needs {:.1} GB memory{have}", m.label, m.mb, m.mem_mb as f32 / 1024.0))
            })
            .collect();
        v.extend(crate::local_whisper::discover());
        return Ok(v);
    }
    if speech {
        match p {
            "deepgram" => {
                return Ok(vec![
                    ("nova-3".into(), "Nova 3 · most accurate".into()),
                    ("nova-2".into(), "Nova 2".into()),
                    ("whisper-large".into(), "Whisper large (hosted)".into()),
                ])
            }
            "elevenlabs" => return Ok(vec![("scribe_v1".into(), "Scribe v1".into())]),
            "remote" => return crate::api::remote_models(cfg).map(|v| v.into_iter().map(|m| (m, String::new())).collect()),
            _ => {}
        }
    }
    match p {
        "claude_sub" => Ok(vec![
            ("haiku".into(), "Haiku · fastest".into()),
            ("sonnet".into(), "Sonnet · balanced".into()),
            ("opus".into(), "Opus · smartest, slower".into()),
            ("fable".into(), "Fable · newest".into()),
        ]),
        "chatgpt_sub" => crate::cli::codex_models(),
        "grok_sub" => crate::cli::grok_models(&cfg.base_url),
        "command" | "off" => Ok(vec![]),
        p if !speech && crate::local_ai::is_local(p) => {
            let models = crate::local_ai::server_models(&cfg.base_url).map_err(|e| {
                if e == "isn't running" {
                    crate::local_ai::explain_unreachable(p)
                } else {
                    e
                }
            })?;
            let best = crate::local_ai::best_model(&models);
            Ok(models
                .into_iter()
                .map(|m| {
                    let note = if Some(&m) == best.as_ref() { "used when Model is blank".to_string() } else { String::new() };
                    (m, note)
                })
                .collect())
        }
        "anthropic" => {
            let key = effective_key(cfg);
            let url = format!("{}/v1/models?limit=100", if base(cfg).is_empty() { "https://api.anthropic.com".into() } else { base(cfg) });
            let v: Value = agent()
                .get(&url)
                .set("x-api-key", &key)
                .set("anthropic-version", "2023-06-01")
                .call()
                .map_err(http_err)?
                .into_json()
                .map_err(|e| e.to_string())?;
            Ok(v["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| {
                    let id = m["id"].as_str()?.to_string();
                    let name = m["display_name"].as_str().unwrap_or("").to_string();
                    Some((id, name))
                })
                .collect())
        }
        _ => {
            if base(cfg).is_empty() {
                return Err("Set the address first".into());
            }
            let mut req = agent().get(&format!("{}/models", base(cfg)));
            let key = effective_key(cfg);
            if !key.is_empty() {
                req = req.set("Authorization", &format!("Bearer {key}"));
            }
            let v: Value = req.call().map_err(http_err)?.into_json().map_err(|e| e.to_string())?;
            let mut out: Vec<(String, String)> = v["data"]
                .as_array()
                .or_else(|| v["models"].as_array())
                .into_iter()
                .flatten()
                .filter_map(|m| {
                    let raw = m["id"].as_str().or_else(|| m["name"].as_str())?;
                    // Gemini lists "models/gemini-…"; the short name is what chat requests take.
                    let id = raw.strip_prefix("models/").unwrap_or(raw).to_string();
                    let note = m["display_name"]
                        .as_str()
                        .or_else(|| m["name"].as_str())
                        .filter(|n| *n != id && *n != raw)
                        .unwrap_or("")
                        .to_string();
                    Some((id, note))
                })
                .filter(|(id, _)| {
                    let l = id.to_lowercase();
                    let audio = l.contains("whisper") || l.contains("transcribe");
                    if speech {
                        audio
                    } else {
                        !audio && !l.contains("embed") && !l.contains("tts") && !l.contains("dall-e") && !l.contains("image")
                    }
                })
                .collect();
            out.sort_by(|a, b| a.0.cmp(&b.0));
            Ok(out)
        }
    }
}

pub fn transcribe(cfg: &ServiceCfg, language: &str, wav: &[u8], hint: &str, speed: &str) -> Result<String, String> {
    transcribe_with(cfg, &SpeechOpts { language: language.into(), hint: hint.into(), speed: speed.into(), ..Default::default() }, wav)
}

/// Everything one recognition needs besides the service and the sound.
#[derive(Clone, Default)]
pub struct SpeechOpts {
    pub language: String,
    /// Priming terms (the vocabulary) that bias the recognizer toward names and jargon.
    pub hint: String,
    pub speed: String,
    /// Any language → English.
    pub translate: bool,
    pub threads: u32,
    pub gpu: bool,
}

pub fn transcribe_with(cfg: &ServiceCfg, o: &SpeechOpts, wav: &[u8]) -> Result<String, String> {
    blocked(cfg, true)?;
    match cfg.preset.as_str() {
        "local_whisper" => {
            return crate::local_whisper::transcribe_opts(
                wav,
                &crate::local_whisper::Opts {
                    language: o.language.clone(),
                    model: cfg.model.clone(),
                    fast: o.speed == "fast",
                    translate: o.translate,
                    prompt: o.hint.clone(),
                    threads: o.threads,
                    gpu: o.gpu,
                },
            )
        }
        "command" => return crate::cli::transcribe(&cfg.base_url, wav),
        "remote" => return crate::api::remote_transcribe(cfg, wav, o),
        "deepgram" => return deepgram(cfg, o, wav),
        "elevenlabs" => return elevenlabs(cfg, o, wav),
        _ => {}
    }
    transcribe_openai(cfg, &o.language, wav, &o.hint, o.translate)
}

/// Deepgram's /listen: the recording as the body, keyterms from the vocabulary.
fn deepgram(cfg: &ServiceCfg, o: &SpeechOpts, wav: &[u8]) -> Result<String, String> {
    let b = if base(cfg).is_empty() { "https://api.deepgram.com/v1".to_string() } else { base(cfg) };
    let model = if cfg.model.trim().is_empty() { "nova-3" } else { cfg.model.trim() };
    let mut url = format!("{b}/listen?model={model}&smart_format=true&punctuate=true");
    if o.language.trim().is_empty() {
        url.push_str("&detect_language=true");
    } else {
        url.push_str(&format!("&language={}", o.language.trim()));
    }
    for term in o.hint.split(',').map(str::trim).filter(|t| !t.is_empty()).take(50) {
        let enc: String = term.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        url.push_str(&format!("&keyterm={enc}"));
    }
    let auth = format!("Token {}", effective_key(cfg));
    let resp = send(|a| a.post(&url).set("Authorization", &auth).set("Content-Type", "audio/wav").send_bytes(wav)).map_err(http_err)?;
    let v: Value = resp.into_json().map_err(|e| format!("Bad reply from Deepgram: {e}"))?;
    v["results"]["channels"][0]["alternatives"][0]["transcript"]
        .as_str()
        .map(|s| s.trim().to_string())
        .ok_or_else(|| "Deepgram didn't return any text".to_string())
}

pub(crate) fn multipart(boundary: &str, fields: &[(&str, &str)], wav: &[u8]) -> Vec<u8> {
    let mut body: Vec<u8> = Vec::with_capacity(wav.len() + 1024);
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// ElevenLabs Scribe: multipart upload, `xi-api-key` header.
fn elevenlabs(cfg: &ServiceCfg, o: &SpeechOpts, wav: &[u8]) -> Result<String, String> {
    let b = if base(cfg).is_empty() { "https://api.elevenlabs.io/v1".to_string() } else { base(cfg) };
    let boundary = format!("----quietflow{}", std::process::id());
    let model = if cfg.model.trim().is_empty() { "scribe_v1" } else { cfg.model.trim() };
    let mut fields = vec![("model_id", model)];
    if !o.language.trim().is_empty() {
        fields.push(("language_code", o.language.trim()));
    }
    let body = multipart(&boundary, &fields, wav);
    let (url, key, ctype) = (format!("{b}/speech-to-text"), effective_key(cfg), format!("multipart/form-data; boundary={boundary}"));
    let resp = send(|a| a.post(&url).set("xi-api-key", &key).set("Content-Type", &ctype).send_bytes(&body)).map_err(http_err)?;
    let v: Value = resp.into_json().map_err(|e| format!("Bad reply from ElevenLabs: {e}"))?;
    v["text"].as_str().map(|s| s.trim().to_string()).ok_or_else(|| "ElevenLabs didn't return any text".to_string())
}

/// Any OpenAI-compatible speech service (OpenAI, Groq, Mistral Voxtral, self-hosted servers).
/// Translation into English uses its /audio/translations.
fn transcribe_openai(cfg: &ServiceCfg, language: &str, wav: &[u8], hint: &str, translate: bool) -> Result<String, String> {
    if base(cfg).is_empty() {
        return Err("Set the speech service address in Settings".into());
    }
    let endpoint = if translate && matches!(cfg.preset.as_str(), "openai" | "groq" | "custom" | "local") { "translations" } else { "transcriptions" };
    let url = format!("{}/audio/{endpoint}", base(cfg));
    let boundary = format!(
        "----quietflow{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    );
    let mut body: Vec<u8> = Vec::with_capacity(wav.len() + 1024);
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    };
    field("model", cfg.model.trim());
    field("response_format", "json");
    if !language.trim().is_empty() && endpoint == "transcriptions" {
        field("language", language.trim());
    }
    if !hint.trim().is_empty() && cfg.preset != "mistral" {
        field("prompt", hint.trim());
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let key = effective_key(cfg);
    let ctype = format!("multipart/form-data; boundary={boundary}");
    let resp = send(|a| {
        let mut req = a.post(&url).set("Content-Type", &ctype);
        if !key.is_empty() {
            req = req.set("Authorization", &format!("Bearer {key}"));
        }
        req.send_bytes(&body)
    })
    .map_err(http_err)?;
    let v: Value = resp.into_json().map_err(|e| format!("Bad reply from speech service: {e}"))?;
    v["text"]
        .as_str()
        .map(|s| s.trim().to_string())
        .ok_or_else(|| "The speech service didn't return any text".to_string())
}

/// Longest answer a local model may give: about three times the dictation (a token is roughly
/// four characters), at least 256 and at most 4096 tokens.
pub fn local_answer_cap(user: &str) -> u32 {
    ((user.chars().count() as u32 / 4) * 3 + 200).clamp(256, 4096)
}

pub fn chat(cfg: &ServiceCfg, system: &str, user: &str, speed: &str) -> Result<String, String> {
    blocked(cfg, false)?;
    if crate::cli::is_cli(&cfg.preset) {
        return crate::cli::chat(cfg, system, user, speed);
    }
    let key = effective_key(cfg);
    if cfg.preset == "anthropic" {
        let url = format!("{}/v1/messages", if base(cfg).is_empty() { "https://api.anthropic.com".into() } else { base(cfg) });
        // Long instructions are kept by Claude between dictations (prompt caching), so it reads
        // only the new words; short ones are below Claude's minimum and sent plainly.
        let system_field = if system.len() > 4000 {
            json!([{"type": "text", "text": system, "cache_control": {"type": "ephemeral"}}])
        } else {
            json!(system)
        };
        // Temperature 0, as the cleanup guide recommends: the same words give the same text.
        let body = json!({
            "model": cfg.model.trim(),
            "max_tokens": 4096,
            "temperature": 0,
            "system": system_field,
            "messages": [{"role": "user", "content": user}],
        });
        let resp = send(|a| {
            a.post(&url)
                .set("x-api-key", &key)
                .set("anthropic-version", "2023-06-01")
                .set("content-type", "application/json")
                .send_json(body.clone())
        })
        .map_err(http_err)?;
        let v: Value = resp.into_json().map_err(|e| format!("Bad reply from Claude: {e}"))?;
        let text: String = v["content"]
            .as_array()
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| p["type"] == "text")
                    .filter_map(|p| p["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default();
        return Ok(text);
    }
    if base(cfg).is_empty() {
        return Err("Set the AI service address in Settings".into());
    }
    let local = crate::local_ai::is_local(&cfg.preset);
    // A local app with no model chosen uses the best one it has.
    let model = if local { crate::local_ai::resolve_model(cfg)? } else { cfg.model.trim().to_string() };
    let url = format!("{}/chat/completions", base(cfg));
    let mut body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
    });
    let mut auto_effort = false;
    if reasoning_model(&model) {
        // These only take their default temperature; how hard they think can be chosen.
        if let Some(effort) = effort_for(cfg, &model, speed) {
            auto_effort = REASONING.lock().map(|r| r.is_empty()).unwrap_or(true);
            body["reasoning_effort"] = json!(effort);
        }
    } else {
        // Temperature 0, as the cleanup guide recommends: the same words give the same text.
        body["temperature"] = json!(0);
    }
    if local {
        // Some small local models never stop on their own: the answer is a tidied copy of the
        // words, so cap it at a few times their length.
        body["max_tokens"] = json!(local_answer_cap(user));
    }
    let post = |body: &Value| {
        send(|a| {
            let mut req = a.post(&url).set("content-type", "application/json");
            if !key.is_empty() {
                req = req.set("Authorization", &format!("Bearer {key}"));
            }
            req.send_json(body.clone())
        })
    };
    let mut result = post(&body);
    // A service that doesn't take the automatic thinking level gets the request without it.
    if auto_effort && matches!(&result, Err(ureq::Error::Status(400, _))) {
        if let Some(o) = body.as_object_mut() {
            o.remove("reasoning_effort");
        }
        result = post(&body);
    }
    let resp = result.map_err(|e| match e {
        ureq::Error::Transport(t) if local => {
            if crate::local_ai::server_models(&cfg.base_url).is_ok() {
                // It's running but the request failed (model crashed, ran out of memory, timed out…).
                return format!("{} didn't finish the answer: {t}", crate::local_ai::server_name(&cfg.preset));
            }
            if cfg.preset == "ollama" && crate::local_ai::ollama_installed() {
                // Start it for next time.
                let _ = crate::local_ai::start_ollama(&crate::local_ai::ollama_api(&cfg.base_url));
            }
            crate::local_ai::explain_unreachable(&cfg.preset)
        }
        other => http_err(other),
    })?;
    let v: Value = resp.into_json().map_err(|e| format!("Bad reply from AI service: {e}"))?;
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(crate::local_ai::strip_thinking)
        .ok_or_else(|| "The AI service didn't return any text".to_string())
}
