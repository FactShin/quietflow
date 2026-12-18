//! System helpers: start at sign-in, the organisation's policy (enforced lockdown), the system's
//! light/dark choice, logs (with a debug mode), the content-free access log, problem reports,
//! updates from GitHub releases (checked against SHA256SUMS.txt), and the Windows tray icon.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- policy

/// What an organisation can enforce on a managed computer.
#[derive(Clone, Copy, Default, Debug)]
pub struct Policy {
    /// Local-only: no cloud speech or AI, no web search, no LAN server.
    pub lockdown: bool,
    /// Meeting recording (the Meetings page) switched off.
    pub meetings_off: bool,
    /// People must acknowledge recording consent before each meeting.
    pub consent_each_time: bool,
}

/// Windows: HKLM\SOFTWARE\Policies\QuietFlow (DWORD Lockdown, DisableMeetings, ConsentEachMeeting).
/// macOS: /Library/Application Support/QuietFlow/policy.json. Linux: /etc/quietflow/policy.json
/// ({"lockdown": true, "disable_meetings": true, "consent_each_meeting": true}).
pub fn policy() -> Policy {
    static P: OnceLock<Policy> = OnceLock::new();
    *P.get_or_init(read_policy)
}

#[cfg(windows)]
fn read_policy() -> Policy {
    let get = |name: &str| reg_dword(true, "SOFTWARE\\Policies\\QuietFlow", name).unwrap_or(0) != 0;
    Policy { lockdown: get("Lockdown"), meetings_off: get("DisableMeetings"), consent_each_time: get("ConsentEachMeeting") }
}

#[cfg(not(windows))]
fn read_policy() -> Policy {
    let path = if cfg!(target_os = "macos") {
        "/Library/Application Support/QuietFlow/policy.json"
    } else {
        "/etc/quietflow/policy.json"
    };
    let v: serde_json::Value = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    Policy {
        lockdown: v["lockdown"].as_bool().unwrap_or(false),
        meetings_off: v["disable_meetings"].as_bool().unwrap_or(false),
        consent_each_time: v["consent_each_meeting"].as_bool().unwrap_or(false),
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn reg_dword(machine: bool, key: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
    let (k, n) = (wide(key), wide(name));
    let mut val: u32 = 0;
    let mut size: u32 = 4;
    let root = if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    let r = unsafe {
        RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut val as *mut u32 as *mut _, &mut size)
    };
    (r == 0).then_some(val)
}

#[cfg(windows)]
fn reg_string(machine: bool, key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let (k, n) = (wide(key), wide(name));
    let mut buf = vec![0u16; 1024];
    let mut size: u32 = (buf.len() * 2) as u32;
    let root = if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    let r = unsafe { RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
    if r != 0 {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

// ---------------------------------------------------------------- light / dark

/// Does the system use a dark theme? Asked at most every 10 seconds.
pub fn system_dark() -> bool {
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    if let Ok(mut l) = LAST.lock() {
        if let Some((t, v)) = *l {
            if t.elapsed() < Duration::from_secs(10) {
                return v;
            }
        }
        let v = read_system_dark();
        *l = Some((Instant::now(), v));
        return v;
    }
    false
}

#[cfg(windows)]
fn read_system_dark() -> bool {
    reg_dword(false, "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "AppsUseLightTheme") == Some(0)
}

#[cfg(target_os = "macos")]
fn read_system_dark() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("dark"))
        .unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_system_dark() -> bool {
    let ask = |schema: &str, key: &str| {
        std::process::Command::new("gsettings")
            .args(["get", schema, key])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase())
            .unwrap_or_default()
    };
    ask("org.gnome.desktop.interface", "color-scheme").contains("dark") || ask("org.gnome.desktop.interface", "gtk-theme").contains("dark")
}

// ---------------------------------------------------------------- start at sign-in

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "quietflow".into())
}

/// Is QuietFlow set to start at sign-in for this account? (and was it set for everyone by the installer?)
pub fn launch_at_login() -> (bool, bool) {
    #[cfg(windows)]
    {
        let user = reg_string(false, RUN_KEY, "QuietFlow").is_some();
        let everyone = reg_string(true, RUN_KEY, "QuietFlow").is_some();
        return (user || everyone, everyone);
    }
    #[cfg(target_os = "macos")]
    {
        return (launch_agent().is_file(), false);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let user = linux_autostart();
        let system = std::path::Path::new("/etc/xdg/autostart/quietflow.desktop").is_file();
        let hidden = std::fs::read_to_string(&user).map(|t| t.contains("Hidden=true")).unwrap_or(false);
        return ((user.is_file() && !hidden) || (system && !hidden), system);
    }
    #[allow(unreachable_code)]
    (false, false)
}

#[cfg(target_os = "macos")]
fn launch_agent() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join("Library/LaunchAgents/app.quietflow.desktop.plist")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_autostart() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("autostart").join("quietflow.desktop")
}

pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
        let key = wide(RUN_KEY);
        let name = wide("QuietFlow");
        unsafe {
            if on {
                let value = wide(&format!("\"{}\" --minimized", exe()));
                let r = RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr() as *const _, (value.len() * 2) as u32);
                if r != 0 {
                    return Err(format!("Couldn't turn on start at sign-in (error {r})."));
                }
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
                if reg_string(true, RUN_KEY, "QuietFlow").is_some() {
                    return Err("The installer set QuietFlow to start for everyone on this PC. Turn it off in Task Manager → Startup apps.".into());
                }
            }
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        let p = launch_agent();
        if on {
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>app.quietflow.desktop</string><key>ProgramArguments</key><array><string>{}</string><string>--minimized</string></array><key>RunAtLoad</key><true/></dict></plist>\n",
                exe()
            );
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::write(&p, plist).map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&p);
        }
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let p = linux_autostart();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=QuietFlow\nExec={} --minimized\nIcon=quietflow\nTerminal=false\nX-GNOME-Autostart-enabled={}\n{}",
            exe(),
            on,
            if on { "" } else { "Hidden=true\n" }
        );
        return std::fs::write(&p, body).map_err(|e| e.to_string());
    }
    #[allow(unreachable_code)]
    Ok(())
}

// ---------------------------------------------------------------- logs

static DEBUG: AtomicBool = AtomicBool::new(false);
static LOG_LOCK: Mutex<()> = Mutex::new(());

pub fn set_debug(on: bool) {
    DEBUG.store(on, Ordering::Relaxed);
}

pub fn logs_dir() -> PathBuf {
    crate::store::data_dir().join("logs")
}

pub fn log_path() -> PathBuf {
    logs_dir().join("quietflow.log")
}

fn append(path: &PathBuf, line: &str) {
    let _g = LOG_LOCK.lock();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Keep each log small: past 2 MB it moves to .1 and starts again.
    if std::fs::metadata(path).map(|m| m.len() > 2_000_000).unwrap_or(false) {
        let _ = std::fs::rename(path, path.with_extension("1.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {line}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"));
    }
}

/// An event worth keeping (errors, starts, settings changes). Never the person's words.
pub fn log(msg: &str) {
    append(&log_path(), msg);
}

/// Detail kept only in debug mode.
pub fn debug(msg: &str) {
    if DEBUG.load(Ordering::Relaxed) {
        append(&log_path(), &format!("[debug] {msg}"));
    }
}

/// Which app or tool asked for what, without any content (MCP, local API, paired computers).
pub fn access(client: &str, what: &str) {
    let enabled = crate::store::Store::load().settings.access_log;
    if enabled {
        append(&logs_dir().join("access.log"), &format!("{client} {what}"));
    }
}

pub fn read_log(path: &PathBuf, max_lines: usize) -> String {
    let t = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = t.lines().collect();
    lines[lines.len().saturating_sub(max_lines)..].join("\n")
}

/// "Report a problem": a zip on the Desktop with the logs, the crash note, settings without any
/// keys or history, and basic facts about this computer. Returns where it was saved.
pub fn report_problem() -> Result<PathBuf, String> {
    let dir = dirs::desktop_dir().or_else(dirs::home_dir).unwrap_or_default();
    let path = dir.join(format!("QuietFlow-report-{}.zip", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let f = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, bytes: &[u8]| -> Result<(), String> {
        z.start_file(name, opts).map_err(|e| e.to_string())?;
        z.write_all(bytes).map_err(|e| e.to_string())
    };
    for (name, p) in [
        ("quietflow.log", log_path()),
        ("quietflow.1.log", log_path().with_extension("1.log")),
        ("access.log", logs_dir().join("access.log")),
        ("crash.log", crate::store::data_dir().join("crash.log")),
    ] {
        if let Ok(b) = std::fs::read(&p) {
            add(name, &b)?;
        }
    }
    let mut s = crate::store::Store::load().settings;
    s.speech.api_key.clear();
    s.cleanup.api_key.clear();
    s.web_search_key.clear();
    s.api_token.clear();
    s.paired.iter_mut().for_each(|d| d.token.clear());
    // Addresses and commands can carry keys or passwords of their own: say only whether they're set.
    for field in [&mut s.speech.base_url, &mut s.cleanup.base_url, &mut s.web_search_url, &mut s.webhook_url, &mut s.hook_command] {
        if !field.is_empty() {
            *field = "(set)".into();
        }
    }
    add("settings.json", serde_json::to_string_pretty(&s).unwrap_or_default().as_bytes())?;
    let info = format!(
        "QuietFlow {}\nSystem: {} {}\nWhisper on this PC: {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        crate::local_whisper::program_path().is_some()
    );
    add("about.txt", info.as_bytes())?;
    z.finish().map_err(|e| e.to_string())?;
    Ok(path)
}

/// Open a folder or file with the system.
pub fn reveal(path: &std::path::Path) {
    crate::local_ai::open_url(&path.display().to_string());
}

// ---------------------------------------------------------------- updates

#[derive(Clone, Debug)]
pub struct Update {
    pub version: String,
    pub notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub sums_url: Option<String>,
    pub page: String,
}

fn agent() -> ureq::Agent {
    #[allow(unused_mut)]
    let mut b = ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).user_agent("QuietFlow");
    #[cfg(not(target_os = "linux"))]
    if let Ok(tls) = native_tls::TlsConnector::new() {
        b = b.tls_connector(std::sync::Arc::new(tls));
    }
    b.build()
}

/// A token for a private repository: GITHUB_TOKEN, or the GitHub CLI's sign-in when installed.
fn github_token() -> Option<String> {
    if let Ok(t) = std::env::var("GITHUB_TOKEN") {
        if !t.trim().is_empty() {
            return Some(t.trim().to_string());
        }
    }
    let gh = crate::cli::find_program("gh", "")?;
    let mut c = std::process::Command::new(gh);
    c.args(["auth", "token"]);
    crate::cli::run(c, "").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn version_tuple(v: &str) -> Vec<u32> {
    v.trim_start_matches('v').split(['.', '-']).filter_map(|p| p.parse().ok()).collect()
}

/// The installer for this computer in a release.
fn pick_asset(names: &[String]) -> Option<String> {
    pick_asset_for(names, std::env::consts::OS, std::env::consts::ARCH)
}

fn pick_asset_for(names: &[String], os: &str, arch: &str) -> Option<String> {
    // macOS installers use uname -m ("arm64"), while Rust calls it "aarch64".
    let suffixes: &[&str] = match (os, arch) {
        ("windows", "x86_64") => &["windows-x64.exe"],
        ("windows", "aarch64") => &["windows-arm64.exe"],
        ("macos", "x86_64") => &["macos-x86_64.dmg"],
        ("macos", "aarch64") => &["macos-arm64.dmg", "macos-aarch64.dmg"],
        ("linux", "x86_64") => &["linux-x64.run", "_amd64.deb"],
        ("linux", "aarch64") => &["linux-arm64.run", "_arm64.deb"],
        _ => return None,
    };
    suffixes.iter().find_map(|suffix| names.iter().find(|n| n.ends_with(suffix)).cloned())
}

#[test]
fn updater_matches_the_packaged_architectures() {
    let cases = [
        ("windows", "x86_64", "windows-x64.exe"),
        ("windows", "aarch64", "windows-arm64.exe"),
        ("macos", "x86_64", "macos-x86_64.dmg"),
        ("macos", "aarch64", "macos-arm64.dmg"),
        ("linux", "x86_64", "linux-x64.run"),
        ("linux", "aarch64", "linux-arm64.run"),
    ];
    let assets: Vec<_> = cases.iter().map(|(_, _, suffix)| format!("QuietFlow-1.4.0-{suffix}")).collect();
    for (os, arch, suffix) in cases {
        assert!(pick_asset_for(&assets, os, arch).unwrap().ends_with(suffix));
    }
    assert!(pick_asset_for(&assets, "windows", "x86").is_none());
}

/// Look for a newer release in `repo` ("owner/name"); "beta" also considers pre-releases.
pub fn check_update(repo: &str, channel: &str) -> Result<Option<Update>, String> {
    let repo = repo.trim().trim_start_matches("https://github.com/").trim_end_matches('/');
    if repo.split('/').count() != 2 {
        return Err("Type the GitHub repository as owner/name.".into());
    }
    let mut req = agent().get(&format!("https://api.github.com/repos/{repo}/releases?per_page=20"));
    if let Some(t) = github_token() {
        req = req.set("Authorization", &format!("Bearer {t}"));
    }
    let v: serde_json::Value = req
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(404, _) => "Release list not found: the repository is private (sign in with the GitHub CLI) or the name is wrong.".to_string(),
            other => format!("Couldn't reach GitHub: {other}"),
        })?
        .into_json()
        .map_err(|e| e.to_string())?;
    let current = version_tuple(env!("CARGO_PKG_VERSION"));
    let mut best: Option<(Vec<u32>, Update)> = None;
    for r in v.as_array().into_iter().flatten() {
        if r["draft"].as_bool().unwrap_or(false) || (r["prerelease"].as_bool().unwrap_or(false) && channel != "beta") {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or("");
        let ver = version_tuple(tag);
        if ver <= current {
            continue;
        }
        let assets: Vec<(String, String)> = r["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| Some((a["name"].as_str()?.to_string(), a["url"].as_str()?.to_string())))
            .collect();
        let names: Vec<String> = assets.iter().map(|a| a.0.clone()).collect();
        let Some(name) = pick_asset(&names) else { continue };
        let url = assets.iter().find(|a| a.0 == name).map(|a| a.1.clone()).unwrap_or_default();
        let sums = assets.iter().find(|a| a.0 == "SHA256SUMS.txt").map(|a| a.1.clone());
        let u = Update {
            version: tag.trim_start_matches('v').to_string(),
            notes: r["body"].as_str().unwrap_or("").chars().take(2000).collect(),
            asset_name: name,
            asset_url: url,
            sums_url: sums,
            page: r["html_url"].as_str().unwrap_or("").to_string(),
        };
        if best.as_ref().map(|(b, _)| ver > *b).unwrap_or(true) {
            best = Some((ver, u));
        }
    }
    Ok(best.map(|b| b.1))
}

fn download_asset(url: &str) -> Result<Vec<u8>, String> {
    let mut req = agent().get(url).set("Accept", "application/octet-stream");
    if let Some(t) = github_token() {
        req = req.set("Authorization", &format!("Bearer {t}"));
    }
    let resp = req.call().map_err(|e| format!("Download failed: {e}"))?;
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Download the update, check it against the release's SHA256SUMS.txt, and start the installer
/// (Windows) or open it (Linux, macOS). Returns a short message.
pub fn install_update(u: &Update, progress: &dyn Fn(String)) -> Result<String, String> {
    progress(format!("Downloading QuietFlow {}…", u.version));
    let bytes = download_asset(&u.asset_url)?;
    let Some(sums_url) = &u.sums_url else {
        return Err("This release has no SHA256SUMS.txt, so the download can't be checked. Get it from the release page instead.".into());
    };
    let sums = String::from_utf8(download_asset(sums_url)?).unwrap_or_default();
    let want = sums
        .lines()
        .find(|l| l.trim_end().ends_with(&u.asset_name))
        .and_then(|l| l.split_whitespace().next())
        .unwrap_or("")
        .to_lowercase();
    let got = sha256_hex(&bytes);
    if want.is_empty() || want != got {
        return Err("The download didn't match the release's checksum, so it wasn't installed.".into());
    }
    let path = std::env::temp_dir().join(&u.asset_name);
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    if cfg!(windows) {
        std::process::Command::new(&path)
            .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok("✔ Checked and installing. QuietFlow closes and the new version starts.".into())
    } else {
        reveal(&path);
        Ok(format!("✔ Checked. Open {} to install it.", path.display()))
    }
}

// ---------------------------------------------------------------- tray icon (Windows)

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayAction {
    Open,
    Dictate,
    Pause,
    Quit,
}

static TRAY_ACTIONS: Mutex<Vec<TrayAction>> = Mutex::new(Vec::new());
static TRAY_WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static TRAY_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn take_tray_actions() -> Vec<TrayAction> {
    TRAY_ACTIONS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

fn push_tray(a: TrayAction) {
    if let Ok(mut v) = TRAY_ACTIONS.lock() {
        v.push(a);
    }
    if let Some(w) = TRAY_WAKE.get() {
        w();
    }
}

#[cfg(windows)]
pub fn spawn_tray(wake: impl Fn() + Send + Sync + 'static) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, LoadIconW, RegisterClassW, TranslateMessage, IDI_APPLICATION, MSG,
        WNDCLASSW, WS_OVERLAPPED,
    };
    if TRAY_WAKE.set(Box::new(wake)).is_err() {
        return; // already running
    }
    std::thread::spawn(|| unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("QuietFlowTray");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(tray_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let title = wide("QuietFlow tray");
        let hwnd = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null());
        if hwnd.is_null() {
            return;
        }
        TRAY_HWND.store(hwnd as isize, Ordering::Relaxed);
        let mut icon = LoadIconW(hinst, 1 as *const u16);
        if icon.is_null() {
            icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        }
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = TRAY_MSG;
        nid.hIcon = icon;
        for (i, c) in "QuietFlow".encode_utf16().enumerate() {
            nid.szTip[i] = c;
        }
        Shell_NotifyIconW(NIM_ADD, &nid);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(windows)]
const TRAY_MSG: u32 = 0x8000 + 1; // WM_APP + 1

#[cfg(windows)]
unsafe extern "system" fn tray_proc(hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DefWindowProcW, DestroyMenu, GetCursorPos, SetForegroundWindow, TrackPopupMenu,
        MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD, WM_LBUTTONUP, WM_RBUTTONUP,
    };
    if msg == TRAY_MSG {
        let ev = (lparam & 0xFFFF) as u32;
        if ev == WM_LBUTTONUP {
            push_tray(TrayAction::Open);
        } else if ev == WM_RBUTTONUP {
            let menu = CreatePopupMenu();
            for (id, label) in [(1usize, "Open QuietFlow"), (2, "Start or stop dictation"), (3, "Pause or resume QuietFlow")] {
                let w = wide(label);
                AppendMenuW(menu, MF_STRING, id, w.as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            let q = wide("Quit QuietFlow");
            AppendMenuW(menu, MF_STRING, 4, q.as_ptr());
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, std::ptr::null());
            DestroyMenu(menu);
            match cmd {
                1 => push_tray(TrayAction::Open),
                2 => push_tray(TrayAction::Dictate),
                3 => push_tray(TrayAction::Pause),
                4 => push_tray(TrayAction::Quit),
                _ => {}
            }
        }
        return 0;
    }
    let _ = wparam;
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// A system notification from the tray icon (reminders, finished meetings) when the window is away.
#[cfg(windows)]
pub fn notify(title: &str, text: &str) {
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_INFO, NIM_MODIFY, NOTIFYICONDATAW};
    let hwnd = TRAY_HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd as _;
        nid.uID = 1;
        nid.uFlags = NIF_INFO;
        for (i, c) in title.encode_utf16().take(63).enumerate() {
            nid.szInfoTitle[i] = c;
        }
        for (i, c) in text.encode_utf16().take(255).enumerate() {
            nid.szInfo[i] = c;
        }
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

/// Remove the tray icon (on quit).
#[cfg(windows)]
pub fn remove_tray() {
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIM_DELETE, NOTIFYICONDATAW};
    let hwnd = TRAY_HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd as _;
        nid.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

#[cfg(not(windows))]
pub fn spawn_tray(_wake: impl Fn() + Send + Sync + 'static) {}

/// Desktop notification: notify-send (Linux) or osascript (macOS).
#[cfg(not(windows))]
pub fn notify(title: &str, text: &str) {
    if cfg!(target_os = "macos") {
        let script = format!("display notification {:?} with title {:?}", text, title);
        let _ = std::process::Command::new("osascript").args(["-e", &script]).spawn();
    } else {
        let _ = std::process::Command::new("notify-send").args([title, text]).spawn();
    }
}

#[cfg(not(windows))]
pub fn remove_tray() {}

pub fn tray_running() -> bool {
    TRAY_HWND.load(Ordering::Relaxed) != 0
}
