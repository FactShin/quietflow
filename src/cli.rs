//! Using subscriptions and local programs: QuietFlow runs the official command-line apps
//! (Claude Code for a Claude plan, Codex for a ChatGPT plan, Grok for a Grok plan) or any
//! command the person types, and reads back what they print.

use crate::store::ServiceCfg;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

/// Longest a program may take before it is stopped.
pub const CLI_TIMEOUT_SECS: u64 = 180;

/// Which program a subscription preset runs.
pub fn cli_program(preset: &str) -> Option<&'static str> {
    match preset {
        "claude_sub" => Some("claude"),
        "chatgpt_sub" => Some("codex"),
        "grok_sub" => Some("grok"),
        _ => None,
    }
}

pub fn is_cli(preset: &str) -> bool {
    cli_program(preset).is_some() || preset == "command"
}

/// Find a program: the path typed in Settings, then PATH, then where its installer puts it.
pub fn find_program(name: &str, configured: &str) -> Option<PathBuf> {
    let c = configured.trim().trim_matches('"');
    if !c.is_empty() {
        let p = PathBuf::from(c);
        return if p.is_file() { Some(p) } else { None };
    }
    let file_names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"].iter().map(|e| format!("{name}.{e}")).collect()
    } else {
        vec![name.to_string()]
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for f in &file_names {
                let p = dir.join(f);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    let home = dirs::home_dir().unwrap_or_default();
    if cfg!(windows) {
        let local = dirs::data_local_dir().unwrap_or_default();
        let roaming = dirs::data_dir().unwrap_or_default();
        let extra: Vec<PathBuf> = match name {
            "claude" => vec![home.join(".local").join("bin").join("claude.exe"), roaming.join("npm").join("claude.cmd")],
            "codex" => vec![
                local.join("Programs").join("OpenAI").join("Codex").join("bin").join("codex.exe"),
                roaming.join("npm").join("codex.cmd"),
            ],
            "grok" => vec![home.join(".grok").join("bin").join("grok.exe")],
            _ => vec![],
        };
        return extra.into_iter().find(|p| p.is_file());
    }
    // macOS / Linux: apps opened from the dock or menu don't see the shell's PATH, so also look
    // where installers usually put these tools.
    let dirs_unix: Vec<PathBuf> = vec![
        home.join(".local").join("bin"),
        home.join(".claude").join("local"),
        home.join(".grok").join("bin"),
        home.join(".npm-global").join("bin"),
        home.join(".cargo").join("bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
    ];
    dirs_unix.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

pub fn temp_path(ext: &str) -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    work_dir().join(format!("qf-{}-{n}.{ext}", std::process::id()))
}

/// An empty folder to run the programs in, so they don't pick up project files.
fn work_dir() -> PathBuf {
    let d = std::env::temp_dir().join("QuietFlow-cli");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub(crate) fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.raw_arg(format!("/S /C \"{line}\""));
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.arg("-c").arg(line);
        c
    }
}

fn tail(s: &str) -> String {
    let t = s.trim();
    let lines: Vec<&str> = t.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect();
    let joined = lines.join(" ");
    joined.chars().take(300).collect()
}

/// Run a program, give it `stdin`, and return what it prints. Stopped after the timeout.
pub fn run(mut cmd: Command, stdin: &str) -> Result<String, String> {
    cmd.current_dir(work_dir());
    run_here(cmd, stdin)
}

/// Like `run`, but keeps the command's own working folder.
pub fn run_here(cmd: Command, stdin: &str) -> Result<String, String> {
    Running::start(cmd)?.finish(stdin)
}

/// A started program that is waiting for its input. Starting the AI app while the person is still
/// talking hides its start-up time; if the dictation is cancelled, dropping this stops the program.
pub struct Running {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    out: Option<std::thread::JoinHandle<Vec<u8>>>,
    err: Option<std::thread::JoinHandle<Vec<u8>>>,
}

impl Running {
    pub fn start(mut cmd: Command) -> Result<Self, String> {
        hide_window(&mut cmd);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Couldn't start the program: {e}"))?;
        let stdin = child.stdin.take();
        let mut out = child.stdout.take().ok_or("no output")?;
        let mut err = child.stderr.take().ok_or("no output")?;
        let out = std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = out.read_to_end(&mut v);
            v
        });
        let err = std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = err.read_to_end(&mut v);
            v
        });
        Ok(Self { child: Some(child), stdin, out: Some(out), err: Some(err) })
    }

    /// Send the first part of the input now, keeping input open. Claude Code gives up waiting if no
    /// input arrives within 3 seconds ("no stdin data received in 3s"), so the opening of the
    /// message is sent the moment it starts and the words follow when the person stops talking.
    pub fn send_early(&mut self, s: &str) {
        if let Some(si) = self.stdin.as_mut() {
            let _ = si.write_all(s.as_bytes());
            let _ = si.flush();
        }
    }

    /// Send the input, close it, wait for the answer.
    pub fn finish(self, input: &str) -> Result<String, String> {
        self.finish_with_timeout(input, CLI_TIMEOUT_SECS)
    }

    fn finish_with_timeout(mut self, input: &str, seconds: u64) -> Result<String, String> {
        if let Some(mut si) = self.stdin.take() {
            let data = input.as_bytes().to_vec();
            std::thread::spawn(move || {
                let _ = si.write_all(&data);
            });
        }
        let mut child = self.child.take().ok_or("program already finished")?;
        let t0 = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {
                    if t0.elapsed() > Duration::from_secs(seconds) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("The program didn't answer within {seconds} seconds"));
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(e) => return Err(format!("The program failed: {e}")),
            }
        };
        let out = String::from_utf8_lossy(&self.out.take().and_then(|h| h.join().ok()).unwrap_or_default()).to_string();
        let err = String::from_utf8_lossy(&self.err.take().and_then(|h| h.join().ok()).unwrap_or_default()).to_string();
        if !status.success() {
            let why = if err.trim().is_empty() { tail(&out) } else { tail(&err) };
            return Err(format!("The program stopped with an error: {why}"));
        }
        Ok(out)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// A subscription app started ahead of time with the cleanup instructions, waiting for the words.
pub struct Prepared {
    run: Running,
    /// What was already sent at start; `finish` sends only the rest of the words.
    sent: String,
    out_file: Option<PathBuf>,
    preset: String,
}

/// Every cleanup message starts with this (see prompt::user), so it can be sent early.
const EARLY: &str = "<transcript>\n";

impl Prepared {
    /// Can this service be started before the words are known? (Claude Code and Codex read the
    /// words from standard input, so yes.)
    pub fn supported(preset: &str) -> bool {
        matches!(preset, "claude_sub" | "chatgpt_sub")
    }

    pub fn start(cfg: &ServiceCfg, system: &str, speed: &str) -> Result<Self, String> {
        let model = cfg.model.trim();
        let fast = speed != "quality";
        match cfg.preset.as_str() {
            "claude_sub" => {
                let exe = find_program("claude", &cfg.base_url).ok_or_else(|| not_found("claude"))?;
                let mut c = Command::new(exe);
                // Without an API key in the environment Claude Code uses the signed-in Claude plan.
                // Safe mode + no MCP servers skips plugins, hooks and memory loading: measured
                // 5.7 s → 3.1 s per cleanup on this PC.
                c.env_remove("ANTHROPIC_API_KEY")
                    .current_dir(work_dir())
                    .args(["-p", "--output-format", "text", "--tools", "", "--no-session-persistence"])
                    .args(["--disable-slash-commands", "--safe-mode", "--strict-mcp-config"])
                    .args(["--system-prompt", system]);
                let model = if model.is_empty() && speed == "fast" { "haiku" } else { model };
                if !model.is_empty() {
                    c.args(["--model", model]);
                }
                if fast {
                    c.args(["--effort", "low"]);
                }
                let mut run = Running::start(c)?;
                run.send_early(EARLY);
                Ok(Self { run, sent: EARLY.to_string(), out_file: None, preset: cfg.preset.clone() })
            }
            "chatgpt_sub" => {
                let exe = find_program("codex", &cfg.base_url).ok_or_else(|| not_found("codex"))?;
                let out_file = temp_path("txt");
                let mut c = Command::new(exe);
                // Without an API key in the environment Codex uses the signed-in ChatGPT plan.
                c.env_remove("OPENAI_API_KEY").env_remove("CODEX_API_KEY")
                    .current_dir(work_dir())
                    .args(["exec", "--skip-git-repo-check", "--ephemeral", "--sandbox", "read-only", "--color", "never"])
                    .args(["--ignore-rules"])
                    .arg("-C")
                    .arg(work_dir())
                    .arg("-o")
                    .arg(&out_file);
                if !model.is_empty() {
                    c.args(["-m", model]);
                }
                let effort = crate::providers::chosen_effort().or_else(|| fast.then(|| "low".to_string()));
                if let Some(level) = effort {
                    c.arg("-c").arg(format!("model_reasoning_effort={level:?}"));
                }
                c.arg("-");
                let mut run = Running::start(c)?;
                let early = format!("{system}\n\n{EARLY}");
                run.send_early(&early);
                Ok(Self { run, sent: EARLY.to_string(), out_file: Some(out_file), preset: cfg.preset.clone() })
            }
            other => Err(format!("{other} can't be started early")),
        }
    }

    pub fn finish(self, user: &str) -> Result<String, String> {
        let Prepared { run, sent, out_file, preset } = self;
        let rest = user.strip_prefix(sent.as_str()).unwrap_or(user);
        let printed = run.finish(rest);
        let written = out_file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        if let Some(f) = &out_file {
            let _ = std::fs::remove_file(f);
        }
        let r = match (written, printed) {
            (Some(w), _) if !w.trim().is_empty() => Ok(w.trim().to_string()),
            (_, Ok(p)) => Ok(p.trim().to_string()),
            (_, Err(e)) => Err(e),
        };
        r.map_err(|e| explain(&preset, e))
    }
}

fn not_found(name: &str) -> String {
    match name {
        "claude" => "Claude Code isn't installed. Install it from claude.com/code and sign in once with your Claude account.".into(),
        "codex" => "Codex isn't installed. Install it from openai.com/codex and sign in once with your ChatGPT account.".into(),
        "grok" => "The Grok app isn't installed. Install it and run `grok login` once.".into(),
        _ => format!("{name} wasn't found"),
    }
}

/// Ask the same Codex installation that will run cleanup. Older releases may only
/// have a cache. Never pass the OpenAI API key to the subscription command.
pub fn codex_models(configured: &str) -> Result<Vec<(String, String)>, String> {
    if let Some(exe) = find_program("codex", configured) {
        let mut cmd = Command::new(exe);
        cmd.env_remove("OPENAI_API_KEY").env_remove("CODEX_API_KEY").current_dir(work_dir()).args(["debug", "models"]);
        if let Ok(text) = Running::start(cmd).and_then(|r| r.finish_with_timeout("", 12)) {
            let models = parse_codex(&text, "Codex");
            if !models.is_empty() {
                return Ok(models);
            }
        }
    }
    let path = std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".codex"))
        .join("models_cache.json");
    let models = parse_codex(&std::fs::read_to_string(path).unwrap_or_default(), "Codex cache");
    if models.is_empty() {
        return Err("Update Codex, sign in to ChatGPT, then select Refresh.".into());
    }
    Ok(models)
}

fn parse_codex(text: &str, source: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    v["models"].as_array().or_else(|| v["data"].as_array()).or_else(|| v.as_array())
        .into_iter().flatten()
        .filter(|m| !matches!(m["visibility"].as_str(), Some("hide" | "hidden" | "none")) && m["hidden"] != true)
        .filter_map(|m| {
            let id = m["slug"].as_str().or_else(|| m["id"].as_str())?.trim();
            let name = m["display_name"].as_str().or_else(|| m["displayName"].as_str()).unwrap_or(id);
            let note = if name == id { source.to_string() } else { format!("{name} · {source}") };
            (!id.is_empty()).then(|| (id.to_string(), note))
        })
        .collect()
}

/// Models the Grok plan offers, from `grok models`.
pub fn grok_models(configured: &str) -> Result<Vec<(String, String)>, String> {
    let exe = find_program("grok", configured).ok_or_else(|| not_found("grok"))?;
    let mut c = Command::new(exe);
    c.arg("models");
    let out = run(c, "")?;
    let mut list = Vec::new();
    for line in out.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("* ").or_else(|| l.strip_prefix("- ")) {
            let id = rest.split_whitespace().next().unwrap_or("").to_string();
            if !id.is_empty() {
                let note = if rest.contains("(default)") { "default".to_string() } else { String::new() };
                list.push((id, note));
            }
        }
    }
    if list.is_empty() {
        return Err("Grok didn't list any models. Sign in first.".into());
    }
    Ok(list)
}

/// Open a window where the person signs in to a subscription app.
pub fn open_sign_in(preset: &str, configured: &str) -> Result<(), String> {
    let name = cli_program(preset).ok_or("Not a subscription option")?;
    let exe = find_program(name, configured).ok_or_else(|| not_found(name))?;
    let args = match name {
        "claude" => "auth login",
        _ => "login",
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        Command::new("cmd")
            .raw_arg(format!("/C start \"Sign in\" \"{}\" {args}", exe.display()))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let script = format!("tell application \"Terminal\" to do script \"'{}' {args}\"", exe.display());
        Command::new("osascript")
            .args(["-e", script.as_str(), "-e", "tell application \"Terminal\" to activate"])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let line = format!("'{}' {args}; echo; read -p 'Press Enter to close' _", exe.display());
        run_in_terminal(&line).map_err(|_| format!("Open a terminal and run: {} {args}", exe.display()))
    }
}

/// Linux: open a terminal window running a shell line (for sign-ins and installs that ask for a
/// password). Tries the terminals of the common desktops: Debian/Ubuntu/Kali/Mint's default
/// (x-terminal-emulator), GNOME, KDE, Xfce, Kali's QTerminal, MATE, LXDE/LXQt, Tilix, kitty,
/// Alacritty, and xterm.
#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn run_in_terminal(line: &str) -> Result<(), String> {
    let terms: &[(&str, &[&str])] = &[
        ("x-terminal-emulator", &["-e"]),
        ("gnome-terminal", &["--"]),
        ("konsole", &["-e"]),
        ("xfce4-terminal", &["-x"]),
        ("qterminal", &["-e"]),
        ("mate-terminal", &["-x"]),
        ("lxterminal", &["-e"]),
        ("lxqt-terminal", &["-e"]),
        ("tilix", &["-e"]),
        ("kitty", &[]),
        ("alacritty", &["-e"]),
        ("xterm", &["-e"]),
    ];
    for (term, flags) in terms {
        if find_program(term, "").is_none() {
            continue;
        }
        if Command::new(term).args(*flags).args(["sh", "-c", line]).spawn().is_ok() {
            return Ok(());
        }
    }
    Err("No terminal app found".into())
}

/// Turn "please log in" style errors into a plain next step.
fn explain(preset: &str, e: String) -> String {
    let l = e.to_lowercase();
    if l.contains("no stdin data") {
        return "The AI app stopped waiting for your words. Please update QuietFlow (Settings shows the version) \
                and try again."
            .into();
    }
    if l.contains("log in") || l.contains("login") || l.contains("sign in") || l.contains("access token") || l.contains("not logged") || l.contains("unauthorized") {
        let app = match preset {
            "claude_sub" => "Claude Code",
            "chatgpt_sub" => "Codex (ChatGPT)",
            _ => "Grok",
        };
        return format!("{app} needs you to sign in. Press “Sign in” in Settings, finish in the window that opens, then try again.");
    }
    e
}

/// Clean up text with a subscription app or a custom command.
pub fn chat(cfg: &ServiceCfg, system: &str, user: &str, speed: &str) -> Result<String, String> {
    if Prepared::supported(&cfg.preset) {
        return Prepared::start(cfg, system, speed).map_err(|e| explain(&cfg.preset, e))?.finish(user);
    }
    chat_inner(cfg, system, user, speed).map_err(|e| explain(&cfg.preset, e))
}

fn chat_inner(cfg: &ServiceCfg, system: &str, user: &str, speed: &str) -> Result<String, String> {
    let model = cfg.model.trim();
    match cfg.preset.as_str() {
        "grok_sub" => {
            let exe = find_program("grok", &cfg.base_url).ok_or_else(|| not_found("grok"))?;
            let prompt_file = temp_path("txt");
            std::fs::write(&prompt_file, user).map_err(|e| e.to_string())?;
            let mut c = Command::new(exe);
            c.arg("--prompt-file")
                .arg(&prompt_file)
                .args(["--output-format", "plain", "--max-turns", "1", "--disable-web-search", "--no-subagents"])
                .args(["--system-prompt-override", system]);
            if !model.is_empty() {
                c.args(["-m", model]);
            }
            if speed != "quality" {
                c.args(["--reasoning-effort", "low"]);
            }
            let r = run(c, "");
            let _ = std::fs::remove_file(&prompt_file);
            r.map(|s| s.trim().to_string())
        }
        "command" => {
            let template = cfg.base_url.trim();
            if template.is_empty() {
                return Err("Type the command to run in Settings".into());
            }
            let sys_file = temp_path("txt");
            let prompt_file = temp_path("txt");
            let _ = std::fs::write(&sys_file, system);
            let _ = std::fs::write(&prompt_file, user);
            let line = template
                .replace("{system_file}", &sys_file.display().to_string())
                .replace("{prompt_file}", &prompt_file.display().to_string())
                .replace("{model}", model);
            let r = run(shell(&line), &format!("{system}\n\n{user}"));
            let _ = std::fs::remove_file(&sys_file);
            let _ = std::fs::remove_file(&prompt_file);
            r.map(|s| s.trim().to_string())
        }
        other => Err(format!("Unknown service {other}")),
    }
}

/// Speech to text with a program on this PC; `{file}` becomes the path of a 16 kHz WAV file.
pub fn transcribe(template: &str, wav: &[u8]) -> Result<String, String> {
    let template = template.trim();
    if template.is_empty() {
        return Err("Type the speech-to-text command in Settings".into());
    }
    let f = temp_path("wav");
    std::fs::write(&f, wav).map_err(|e| e.to_string())?;
    let path = format!("\"{}\"", f.display());
    let line = if template.contains("{file}") { template.replace("{file}", &path) } else { format!("{template} {path}") };
    let r = run(shell(&line), "");
    let _ = std::fs::remove_file(&f);
    r.map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn codex_accepts_new_and_old_catalogs_and_skips_internal_entries() {
        let json = r#"{"models":[
            {"slug":"gpt-6.3-astra","display_name":"Astra","visibility":"list"},
            {"slug":"future-model"}, {"id":"another","displayName":"Another"},
            {"slug":"private","visibility":"hide"},{"slug":"internal","hidden":true},{"slug":""}
        ]}"#;
        let result = parse_codex(json, "Codex");
        assert_eq!(result.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["gpt-6.3-astra", "future-model", "another"]);
        assert_eq!(parse_codex(r#"[{"id":"older"}]"#, "Codex cache")[0].1, "Codex cache");
        assert!(parse_codex("corrupt", "Codex").is_empty());
    }
}
