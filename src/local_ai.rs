//! AI that runs on this computer, with as little setup as possible:
//! - finds local AI apps that are already running (Ollama, LM Studio, Jan, llama.cpp / LocalAI,
//!   GPT4All, KoboldCpp, text-generation-webui, vLLM, Msty) and the models they have;
//! - installs Ollama and downloads a model with one click (Windows), and starts Ollama when needed;
//! - loads the model while the person is still talking, so the first cleanup is quick.

use crate::store::ServiceCfg;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Local AI apps QuietFlow looks for: (preset id, name, OpenAI-compatible address, where to get it).
pub const SERVERS: &[(&str, &str, &str, &str)] = &[
    ("ollama", "Ollama", "http://127.0.0.1:11434/v1", "https://ollama.com/download"),
    ("lmstudio", "LM Studio", "http://127.0.0.1:1234/v1", "https://lmstudio.ai"),
    ("jan", "Jan", "http://127.0.0.1:1337/v1", "https://jan.ai"),
    ("llamacpp", "llama.cpp / LocalAI", "http://127.0.0.1:8080/v1", "https://github.com/ggml-org/llama.cpp"),
    ("gpt4all", "GPT4All", "http://127.0.0.1:4891/v1", "https://www.nomic.ai/gpt4all"),
    ("koboldcpp", "KoboldCpp", "http://127.0.0.1:5001/v1", "https://github.com/LostRuins/koboldcpp"),
    ("textgen", "text-generation-webui", "http://127.0.0.1:5000/v1", "https://github.com/oobabooga/text-generation-webui"),
    ("vllm", "vLLM", "http://127.0.0.1:8000/v1", "https://docs.vllm.ai"),
    ("msty", "Msty", "http://127.0.0.1:10000/v1", "https://msty.app"),
];

/// Is this preset one of the local AI apps above?
pub fn is_local(preset: &str) -> bool {
    SERVERS.iter().any(|s| s.0 == preset)
}

pub fn server_name(preset: &str) -> &'static str {
    SERVERS.iter().find(|s| s.0 == preset).map(|s| s.1).unwrap_or("The local AI app")
}

pub fn download_page(preset: &str) -> &'static str {
    SERVERS.iter().find(|s| s.0 == preset).map(|s| s.3).unwrap_or("https://ollama.com/download")
}

/// A local AI app that answered.
#[derive(Clone, Debug)]
pub struct Found {
    pub preset: String,
    pub name: String,
    pub base_url: String,
    pub models: Vec<String>,
}

/// Requests to this computer: give up quickly when nothing is listening.
fn quick_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(500))
        .timeout(Duration::from_secs(4))
        .build()
}

/// Speech, embedding, image and ranking models can't tidy text, so they're left out.
pub fn is_chat_model(id: &str) -> bool {
    let l = id.to_lowercase();
    ![
        "whisper", "transcribe", "embed", "tts", "dall-e", "image", "rerank", "bge-", "nomic-", "clip", "vision-encoder",
    ]
    .iter()
    .any(|w| l.contains(w))
}

/// Chat models a local server offers.
pub fn server_models(base: &str) -> Result<Vec<String>, String> {
    let url = format!("{}/models", base.trim().trim_end_matches('/'));
    let v: Value = quick_agent()
        .get(&url)
        .call()
        .map_err(|e| match e {
            ureq::Error::Transport(_) => "isn't running".to_string(),
            other => other.to_string(),
        })?
        .into_json()
        .map_err(|e| e.to_string())?;
    let mut out: Vec<String> = v["data"]
        .as_array()
        .or_else(|| v["models"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()).or_else(|| m["model"].as_str()).map(String::from))
        .filter(|id| is_chat_model(id))
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// Look for every known local AI app at once (each check is one quick request to this computer).
pub fn scan() -> Vec<Found> {
    let handles: Vec<_> = SERVERS
        .iter()
        .map(|&(preset, name, base, _)| {
            std::thread::spawn(move || {
                server_models(base).ok().map(|models| Found {
                    preset: preset.into(),
                    name: name.into(),
                    base_url: base.into(),
                    models,
                })
            })
        })
        .collect();
    let mut found: Vec<Found> = handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect();
    // A Whisper server on vLLM's port answers too, but has no chat models: only list it if useful.
    found.retain(|f| !(f.preset == "vllm" && f.models.is_empty()));
    found
}

/// The model to use when none is chosen: small, quick instruction models that tidy text well come
/// first; "thinking" models (slow for this job) last.
pub fn best_model(models: &[String]) -> Option<String> {
    const PREFER: &[&str] = &[
        "llama3.2", "qwen2.5", "gemma3", "phi4-mini", "gemma2", "llama3.1", "mistral", "phi3", "qwen3", "llama",
    ];
    for p in PREFER {
        if let Some(m) = models.iter().find(|m| m.to_lowercase().contains(p)) {
            return Some(m.clone());
        }
    }
    models.iter().find(|m| !m.to_lowercase().contains("r1")).or(models.first()).cloned()
}

// ---------------------------------------------------------------- Ollama

pub const OLLAMA_API: &str = "http://127.0.0.1:11434";
pub const OLLAMA_SETUP_URL: &str = "https://ollama.com/download/OllamaSetup.exe";

/// Models offered for one-click download: (name, description, download size).
pub const OLLAMA_MODELS: &[(&str, &str, &str)] = &[
    ("llama3.2:3b", "Llama 3.2 3B · recommended: quick and tidy", "2.0 GB"),
    ("qwen2.5:1.5b", "Qwen 2.5 1.5B · fastest, good for older PCs", "1.0 GB"),
    ("gemma3:4b", "Gemma 3 4B · more careful writing", "3.3 GB"),
    ("qwen2.5:7b", "Qwen 2.5 7B · best writing, needs a fast PC", "4.7 GB"),
];
pub const RECOMMENDED_MODEL: &str = "llama3.2:3b";

/// The Ollama address behind an OpenAI-style "/v1" address.
pub fn ollama_api(base_url: &str) -> String {
    let b = base_url.trim().trim_end_matches('/');
    let b = b.strip_suffix("/v1").unwrap_or(b);
    if b.is_empty() {
        OLLAMA_API.to_string()
    } else {
        b.to_string()
    }
}

pub fn ollama_program() -> Option<PathBuf> {
    if let Some(p) = crate::cli::find_program("ollama", "") {
        return Some(p);
    }
    let candidates: Vec<PathBuf> = if cfg!(windows) {
        let local = dirs::data_local_dir().unwrap_or_default();
        vec![local.join("Programs").join("Ollama").join("ollama.exe")]
    } else if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Applications/Ollama.app/Contents/Resources/ollama"), PathBuf::from("/usr/local/bin/ollama")]
    } else {
        vec![PathBuf::from("/usr/local/bin/ollama"), PathBuf::from("/usr/bin/ollama")]
    };
    candidates.into_iter().find(|p| p.is_file())
}

/// Where Ollama keeps its models.
pub fn ollama_models_dir() -> PathBuf {
    match std::env::var_os("OLLAMA_MODELS") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => dirs::home_dir().unwrap_or_default().join(".ollama").join("models"),
    }
}

pub fn ollama_installed() -> bool {
    ollama_program().is_some()
}

pub fn ollama_running(api: &str) -> bool {
    quick_agent().get(&format!("{api}/api/version")).call().is_ok()
}

/// Start Ollama in the background if it's installed and not running yet.
pub fn start_ollama(api: &str) -> Result<(), String> {
    if ollama_running(api) {
        return Ok(());
    }
    let exe = ollama_program().ok_or("Ollama isn't installed yet.")?;
    // Prefer Ollama's own tray app on Windows (it starts the server and keeps it running).
    let tray = exe.with_file_name("ollama app.exe");
    let mut c = if cfg!(windows) && tray.is_file() {
        Command::new(&tray)
    } else {
        let mut c = Command::new(&exe);
        c.arg("serve");
        c
    };
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    crate::cli::hide_window(&mut c);
    c.spawn().map_err(|e| format!("Couldn't start Ollama: {e}"))?;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(250));
        if ollama_running(api) {
            return Ok(());
        }
    }
    Err("Ollama didn't start. Open the Ollama app once, then try again.".into())
}

/// Download and install Ollama (Windows: silently, just for this user), then start it.
/// Elsewhere the download page is opened.
pub fn install_ollama(progress: &dyn Fn(String)) -> Result<(), String> {
    if ollama_installed() {
        progress("Starting Ollama…".into());
        return start_ollama(OLLAMA_API);
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        // Linux: Ollama's official install script, in a terminal so it can ask for the password.
        let line = "echo 'Installing Ollama (free local AI) for QuietFlow...'; \
                    curl -fsSL https://ollama.com/install.sh | sh; echo; \
                    echo 'Done. You can close this window.'; read _";
        if crate::cli::run_in_terminal(line).is_err() {
            open_url("https://ollama.com/download/linux");
            return Err("Install Ollama from the page that just opened, then press Look again.".into());
        }
        progress("Installing Ollama in the terminal window (it asks for your password)…".into());
        let t0 = Instant::now();
        while !ollama_installed() && t0.elapsed() < Duration::from_secs(20 * 60) {
            std::thread::sleep(Duration::from_secs(2));
        }
        if !ollama_installed() {
            return Err("Ollama wasn't installed. Try again, or install it from ollama.com.".into());
        }
        progress("Starting Ollama…".into());
        return start_ollama(OLLAMA_API);
    }
    #[cfg(target_os = "macos")]
    {
        open_url("https://ollama.com/download/mac");
        return Err("Install Ollama from the page that just opened, then press Look again.".into());
    }
    #[allow(unreachable_code)]
    let setup = std::env::temp_dir().join("QuietFlow-OllamaSetup.exe");
    crate::local_whisper::download(OLLAMA_SETUP_URL, &setup, "Ollama", progress)?;
    progress("Installing Ollama (about a minute)…".into());
    let status = Command::new(&setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"])
        .status()
        .map_err(|e| format!("Couldn't run the Ollama installer: {e}"))?;
    let _ = std::fs::remove_file(&setup);
    if !status.success() {
        return Err(format!("The Ollama installer stopped (code {}).", status.code().unwrap_or(-1)));
    }
    let t0 = Instant::now();
    while !ollama_installed() && t0.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(500));
    }
    progress("Starting Ollama…".into());
    start_ollama(OLLAMA_API)
}

/// Download a model into Ollama, reporting progress.
pub fn pull(api: &str, model: &str, progress: &dyn Fn(String)) -> Result<(), String> {
    start_ollama(api)?;
    progress(format!("Getting {model} ready…"));
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(900))
        .build();
    let resp = agent
        .post(&format!("{api}/api/pull"))
        .send_json(json!({"model": model, "stream": true}))
        .map_err(|e| format!("Ollama couldn't download {model}: {e}"))?;
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut space_checked = false;
    for line in BufReader::new(resp.into_reader()).lines() {
        let line = line.map_err(|e| format!("The download was interrupted: {e}"))?;
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(e) = v["error"].as_str() {
            let l = e.to_lowercase();
            if l.contains("not enough space") || l.contains("no space left") {
                return Err(format!("The disk is full, so {model} couldn't be downloaded. Free up some space and try again."));
            }
            return Err(format!("Ollama: {e}"));
        }
        // The model itself is the one big part: make sure it fits before Ollama fills the disk.
        if let (false, Some(done), Some(total)) = (space_checked, v["completed"].as_u64(), v["total"].as_u64()) {
            if total > 100_000_000 {
                space_checked = true;
                if let Some(free) = crate::winapi::free_bytes(&ollama_models_dir()) {
                    let need = total.saturating_sub(done) + 300_000_000;
                    if free < need {
                        return Err(format!(
                            "Not enough free disk space for {model}: it needs about {:.1} GB and this PC has {:.1} GB free.",
                            need as f64 / 1e9,
                            free as f64 / 1e9
                        ));
                    }
                }
            }
        }
        let status = v["status"].as_str().unwrap_or("");
        if status == "success" {
            progress(format!("✔ {model} is downloaded"));
            return Ok(());
        }
        if last.elapsed() >= Duration::from_millis(300) {
            last = Instant::now();
            match (v["completed"].as_u64(), v["total"].as_u64()) {
                (Some(d), Some(t)) if t > 0 => progress(format!(
                    "Downloading {model}… {:.2} of {:.1} GB ({}%)",
                    d as f64 / 1e9,
                    t as f64 / 1e9,
                    d * 100 / t
                )),
                _ => progress(format!("{model}: {status}")),
            }
        }
    }
    Err("The download stopped before it finished.".into())
}

/// Everything needed for free on-PC cleanup, in one go: install Ollama if needed, start it, and
/// download the recommended model if it has none. Returns the settings to use.
pub fn setup_ollama(progress: &dyn Fn(String)) -> Result<ServiceCfg, String> {
    install_ollama(progress)?;
    let base = format!("{OLLAMA_API}/v1");
    let mut models = server_models(&base).unwrap_or_default();
    if models.is_empty() {
        pull(OLLAMA_API, RECOMMENDED_MODEL, progress)?;
        models = server_models(&base).unwrap_or_default();
    }
    let model = best_model(&models).unwrap_or_else(|| RECOMMENDED_MODEL.into());
    progress(format!("✔ Ollama is ready with {model}. Nothing leaves this PC."));
    Ok(ServiceCfg { preset: "ollama".into(), base_url: base, model, api_key: String::new() })
}

/// While the person is still talking: start Ollama if it isn't running and load the model into
/// memory (kept for 30 minutes), so the cleanup that follows doesn't wait for it.
pub fn prewarm(cfg: &ServiceCfg) {
    if cfg.preset != "ollama" {
        return;
    }
    let api = ollama_api(&cfg.base_url);
    let base = cfg.base_url.clone();
    let mut model = cfg.model.trim().to_string();
    std::thread::spawn(move || {
        if !ollama_running(&api) && ollama_installed() {
            let _ = start_ollama(&api);
        }
        if model.is_empty() {
            match server_models(&base).ok().and_then(|m| best_model(&m)) {
                Some(m) => model = m,
                None => return,
            }
        }
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(120)).build();
        let _ = agent
            .post(&format!("{api}/api/generate"))
            .send_json(json!({"model": model, "keep_alive": "30m"}));
    });
}

/// The model to use for a local preset: the chosen one, or the best one the app has.
pub fn resolve_model(cfg: &ServiceCfg) -> Result<String, String> {
    if !cfg.model.trim().is_empty() {
        return Ok(cfg.model.trim().to_string());
    }
    let models = server_models(&cfg.base_url).map_err(|e| format!("{} {e}.", server_name(&cfg.preset)))?;
    best_model(&models).ok_or_else(|| format!("{} has no models yet: download one first.", server_name(&cfg.preset)))
}

/// A plain-words reason a local app can't be reached, with what to do.
pub fn explain_unreachable(preset: &str) -> String {
    match preset {
        "ollama" if !ollama_installed() => "Ollama isn't installed. Press \"Set up free local AI\" in Settings.".into(),
        "ollama" => "Ollama isn't running. QuietFlow tries to start it; you can also open the Ollama app.".into(),
        p => format!("{} isn't running. Open it and start its local server, then try again.", server_name(p)),
    }
}

// ---------------------------------------------------------------- first start

/// The easiest AI that works on this computer right now, without asking anything: a subscription
/// app that's installed (Claude Code, then Codex), else a running local AI app that has a model,
/// else Ollama if it's installed and has a model.
pub fn find_working() -> Option<ServiceCfg> {
    for (preset, prog) in [("claude_sub", "claude"), ("chatgpt_sub", "codex")] {
        if crate::cli::find_program(prog, "").is_some() {
            return Some(ServiceCfg { preset: preset.into(), ..Default::default() }.blank());
        }
    }
    let mut found = scan();
    found.sort_by_key(|f| if f.preset == "ollama" { 0 } else { 1 });
    if let Some(f) = found.into_iter().find(|f| !f.models.is_empty()) {
        let model = best_model(&f.models).unwrap_or_default();
        return Some(ServiceCfg { preset: f.preset, base_url: f.base_url, model, api_key: String::new() });
    }
    if ollama_installed() && start_ollama(OLLAMA_API).is_ok() {
        let base = format!("{OLLAMA_API}/v1");
        if let Some(model) = server_models(&base).ok().and_then(|m| best_model(&m)) {
            return Some(ServiceCfg { preset: "ollama".into(), base_url: base, model, api_key: String::new() });
        }
    }
    None
}

/// Once per computer, on the first start: if the AI chosen for cleanup can't work here (say Claude
/// Code isn't installed on this PC), switch to one that does. When nothing is found, cleanup is
/// turned off (Whisper already adds punctuation) and Home offers the one-click free local setup.
pub fn first_start_check(store: &std::sync::Arc<Mutex<crate::store::Store>>) {
    let (checked, cleanup) = {
        let s = store.lock().unwrap_or_else(|e| e.into_inner());
        (s.settings.ai_auto_checked, s.settings.cleanup.clone())
    };
    if checked {
        return;
    }
    let broken = crate::providers::setup_problem(&cleanup, false).is_some();
    let replacement = if broken { find_working() } else { None };
    let mut s = store.lock().unwrap_or_else(|e| e.into_inner());
    if broken {
        s.settings.cleanup = replacement.unwrap_or_else(|| ServiceCfg { preset: "off".into(), ..Default::default() }.blank());
    }
    s.settings.ai_auto_checked = true;
    s.save();
}

/// Set up free on-PC cleanup in the background (installer option or Home button), showing
/// progress through `status()` and switching cleanup to it when done.
pub fn setup_in_background(store: std::sync::Arc<Mutex<crate::store::Store>>, wake: impl Fn() + Send + 'static) {
    if matches!(status(), Some((true, _))) {
        return;
    }
    set_status(true, "Setting up free local AI…");
    std::thread::spawn(move || {
        let r = setup_ollama(&|m| {
            set_status(true, m);
            wake();
        });
        match r {
            Ok(cfg) => {
                let model = cfg.model.clone();
                let mut s = store.lock().unwrap_or_else(|e| e.into_inner());
                s.settings.cleanup = cfg;
                s.settings.ai_auto_checked = true;
                s.save();
                set_status(false, format!("✔ Free local AI is ready (Ollama with {model}). Nothing leaves this PC."));
            }
            Err(e) => set_status(false, format!("Local AI setup stopped: {e}")),
        }
        SETUP_DONE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        wake();
    });
}

// ---------------------------------------------------------------- shared progress

/// Progress of a setup started outside the window (first start, or the installer's option),
/// shown by Settings and Home: (still working, message).
pub static SETUP_STATUS: Mutex<Option<(bool, String)>> = Mutex::new(None);
/// Counts finished background setups, so open windows know to look again.
pub static SETUP_DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_status(working: bool, msg: impl Into<String>) {
    *SETUP_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some((working, msg.into()));
}

pub fn status() -> Option<(bool, String)> {
    SETUP_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Open a web page in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// Remove a reasoning model's "thinking" (`<think>…</think>`) from its answer.
pub fn strip_thinking(s: &str) -> String {
    let mut out = s.to_string();
    while let Some(a) = out.find("<think>") {
        match out[a..].find("</think>") {
            Some(b) => out.replace_range(a..a + b + "</think>".len(), ""),
            None => {
                out.truncate(a);
                break;
            }
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_is_removed() {
        assert_eq!(strip_thinking("<think>hmm, a list</think>\n1. Milk"), "1. Milk");
        assert_eq!(strip_thinking("Hello there."), "Hello there.");
        assert_eq!(strip_thinking("Done.<think>never closed"), "Done.");
    }

    #[test]
    fn picks_a_quick_instruction_model() {
        let m: Vec<String> = ["deepseek-r1:8b", "nomic-embed-text", "llama3.2:3b"].iter().map(|s| s.to_string()).collect();
        let chat: Vec<String> = m.into_iter().filter(|x| is_chat_model(x)).collect();
        assert_eq!(best_model(&chat).as_deref(), Some("llama3.2:3b"));
        assert_eq!(best_model(&["deepseek-r1:8b".into(), "foo:1b".into()]).as_deref(), Some("foo:1b"));
    }

    #[test]
    fn ollama_address_from_v1() {
        assert_eq!(ollama_api("http://localhost:11434/v1/"), "http://localhost:11434");
        assert_eq!(ollama_api(""), OLLAMA_API);
    }
}
