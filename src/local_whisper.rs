//! Free, private speech-to-text on this PC: whisper.cpp's command-line program and a Whisper model,
//! shipped by the installer or downloaded into the QuietFlow data folder. Downloads resume after
//! an interruption and are checked against the SHA-256 Hugging Face publishes for each file.
//! Model files can also come from any folder (found automatically), a Hugging Face link, or a
//! linked folder used where it is. On Windows with an NVIDIA graphics card the CUDA build can be
//! used, falling back to the processor build if it fails.

use crate::cli;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// whisper.cpp release asset for this kind of computer. macOS has none: there the program comes
/// from Homebrew (`brew install whisper-cpp`), and QuietFlow still downloads the model itself.
pub fn asset() -> Option<&'static str> {
    if cfg!(windows) {
        Some(if cfg!(target_arch = "aarch64") { "whisper-bin-win-cpu-arm64.zip" } else { "whisper-bin-x64.zip" })
    } else if cfg!(target_os = "linux") {
        Some(if cfg!(target_arch = "aarch64") { "whisper-bin-ubuntu-arm64.tar.gz" } else { "whisper-bin-ubuntu-x64.tar.gz" })
    } else {
        None
    }
}

const PROGRAM: &str = if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" };

pub const RELEASES_URL: &str = "https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=15";
pub const MODEL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";

/// A model in the catalogue.
pub struct Model {
    pub file: &'static str,
    pub label: &'static str,
    /// Download size, MB.
    pub mb: u32,
    /// Memory while running, MB (whisper.cpp's published figures, rounded).
    pub mem_mb: u32,
    pub english_only: bool,
    pub publisher: &'static str,
    pub license: &'static str,
    /// Full address when the model isn't in the main whisper.cpp repository.
    pub url: &'static str,
}

const OPENAI: &str = "OpenAI (model), ggml-org (whisper.cpp file)";
const DISTIL: &str = "Hugging Face distil-whisper";

/// Whisper models that can be downloaded, fastest first.
pub const MODELS: &[Model] = &[
    Model { file: "ggml-tiny.en.bin", label: "Tiny · English · fastest", mb: 75, mem_mb: 273, english_only: true, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-tiny.en-q5_1.bin", label: "Tiny · English · compressed", mb: 31, mem_mb: 200, english_only: true, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-tiny.bin", label: "Tiny · any language", mb: 75, mem_mb: 273, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-base.en.bin", label: "Base · English · fast (recommended)", mb: 142, mem_mb: 388, english_only: true, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-base.en-q5_1.bin", label: "Base · English · compressed", mb: 57, mem_mb: 300, english_only: true, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-base.bin", label: "Base · any language", mb: 142, mem_mb: 388, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-small.en.bin", label: "Small · English · more accurate", mb: 466, mem_mb: 852, english_only: true, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-small.en-q5_1.bin", label: "Small · English · compressed", mb: 181, mem_mb: 600, english_only: true, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-small.bin", label: "Small · any language · more accurate", mb: 466, mem_mb: 852, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-medium.en-q5_0.bin", label: "Medium · English · compressed", mb: 514, mem_mb: 1100, english_only: true, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-medium.bin", label: "Medium · any language", mb: 1500, mem_mb: 2100, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-large-v3-turbo-q5_0.bin", label: "Large v3 Turbo · any language · compressed", mb: 547, mem_mb: 1300, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-large-v3-turbo-q8_0.bin", label: "Large v3 Turbo · any language · near full quality", mb: 834, mem_mb: 1600, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-large-v3-turbo.bin", label: "Large v3 Turbo · any language · full", mb: 1620, mem_mb: 2300, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-large-v3-q5_0.bin", label: "Large v3 · any language · compressed", mb: 1080, mem_mb: 2000, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model { file: "ggml-large-v3.bin", label: "Large v3 · any language · most accurate, slowest", mb: 3100, mem_mb: 3900, english_only: false, publisher: OPENAI, license: "MIT", url: "" },
    Model {
        file: "ggml-distil-large-v3.bin",
        label: "Distil Large v3 · English · large-model accuracy, faster",
        mb: 1520,
        mem_mb: 2000,
        english_only: true,
        publisher: DISTIL,
        license: "MIT",
        url: "https://huggingface.co/distil-whisper/distil-large-v3-ggml/resolve/main/ggml-distil-large-v3.bin",
    },
];

/// English "base" model, about 142 MB: quick on a laptop CPU.
pub const MODEL_FILE: &str = "ggml-base.en.bin";

pub fn catalogue(file: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.file == file)
}

pub fn dir() -> PathBuf {
    crate::store::data_dir().join("whisper")
}

/// A folder of model files linked in Settings (used where it is, never copied).
static EXTRA_FOLDER: Mutex<String> = Mutex::new(String::new());

pub fn set_models_folder(f: &str) {
    if let Ok(mut g) = EXTRA_FOLDER.lock() {
        *g = f.trim().to_string();
    }
}

fn extra_folder() -> Option<PathBuf> {
    let f = EXTRA_FOLDER.lock().ok()?.clone();
    (!f.is_empty()).then(|| PathBuf::from(f))
}

/// Whisper shipped by the installer, next to the program: `whisper\bin\whisper-cli.exe` and
/// `whisper\models\ggml-base.en.bin`. Used before anything downloaded.
pub fn bundled_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join("whisper"))
}

fn model_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(b) = bundled_dir() {
        v.push(b.join("models"));
    }
    v.push(dir());
    v.push(dir().join("models"));
    if let Some(e) = extra_folder() {
        v.push(e);
    }
    v
}

/// The model in use: a catalogue name, a file found in a models folder, or a full path.
pub fn model_file(chosen: &str) -> String {
    let c = chosen.trim();
    if c.is_empty() {
        MODEL_FILE.to_string()
    } else {
        c.to_string()
    }
}

/// Where a model is: a full path as given, the installer's copy, the downloads, or the linked folder.
pub fn model_path_for(chosen: &str) -> PathBuf {
    let file = model_file(chosen);
    let p = PathBuf::from(&file);
    if p.is_absolute() {
        return p;
    }
    for d in model_dirs() {
        let candidate = d.join(&file);
        if candidate.is_file() {
            return candidate;
        }
    }
    dir().join(file)
}

pub fn model_installed(chosen: &str) -> bool {
    model_path_for(chosen).is_file()
}

/// English-only models only understand English (they can't detect or translate).
pub fn english_only(chosen: &str) -> bool {
    let f = model_file(chosen);
    catalogue(&f).map(|m| m.english_only).unwrap_or_else(|| f.contains(".en"))
}

/// Model files dropped into a models folder that aren't in the catalogue: (name or path, label).
pub fn discover() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for d in model_dirs() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let ok = p.is_file() && (name.ends_with(".bin") || name.ends_with(".gguf")) && !name.ends_with(".part");
            if !ok || catalogue(&name).is_some() || out.iter().any(|(n, _)| *n == name) {
                continue;
            }
            let mb = p.metadata().map(|m| m.len() / 1_048_576).unwrap_or(0);
            let linked = extra_folder().map(|x| d == x).unwrap_or(false);
            out.push((name, format!("Your model · {mb} MB{}", if linked { " · linked folder" } else { "" })));
        }
    }
    out
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(root).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_file(&p, name) {
                return Some(f);
            }
        } else if p.file_name().map(|n| n.eq_ignore_ascii_case(name)).unwrap_or(false) {
            return Some(p);
        }
    }
    None
}

pub fn program_path() -> Option<PathBuf> {
    bundled_dir()
        .and_then(|b| find_file(&b.join("bin"), PROGRAM))
        .or_else(|| find_file(&dir().join("bin"), PROGRAM))
        .or_else(|| if cfg!(windows) { find_file(&dir().join("bin"), "main.exe") } else { None })
        .or_else(|| if cfg!(windows) { None } else { cli::find_program("whisper-cli", "") })
}

/// The NVIDIA (CUDA) build, when downloaded (Windows x64).
pub fn gpu_program_path() -> Option<PathBuf> {
    find_file(&dir().join("bin-gpu"), PROGRAM)
}

/// Is an NVIDIA graphics card here (its driver tool is installed)?
pub fn has_nvidia() -> bool {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return false;
    }
    Path::new("C:\\Windows\\System32\\nvidia-smi.exe").is_file() || cli::find_program("nvidia-smi", "").is_some()
}

pub fn installed_with(chosen: &str) -> bool {
    program_path().is_some() && model_installed(chosen)
}

fn agent(redirects: bool) -> ureq::Agent {
    #[allow(unused_mut)]
    let mut b = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(90))
        .redirects(if redirects { 8 } else { 0 })
        .user_agent("QuietFlow");
    // Linux uses ureq's built-in rustls; Windows and macOS the system's TLS.
    #[cfg(not(target_os = "linux"))]
    if let Ok(tls) = native_tls::TlsConnector::new() {
        b = b.tls_connector(std::sync::Arc::new(tls));
    }
    b.build()
}

/// SHA-256 and size Hugging Face publishes for a file (its X-Linked-Etag / X-Linked-Size headers).
fn published_checksum(url: &str) -> Option<(String, u64)> {
    if !url.contains("huggingface.co") {
        return None;
    }
    let resp = agent(false).head(url).call().ok()?;
    let sha = resp.header("x-linked-etag")?.trim_matches('"').to_lowercase();
    let size = resp.header("x-linked-size").and_then(|s| s.parse().ok()).unwrap_or(0);
    (sha.len() == 64).then_some((sha, size))
}

fn sha256_file(p: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Download `url` to `to`. An interrupted download continues where it stopped (`.part` file);
/// files Hugging Face publishes a checksum for are checked before use.
pub fn download(url: &str, to: &Path, label: &str, progress: &dyn Fn(String)) -> Result<(), String> {
    let expected = published_checksum(url);
    let tmp = to.with_extension("part");
    let mut have = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    if let Some((_, size)) = &expected {
        if *size > 0 && have > *size {
            let _ = std::fs::remove_file(&tmp);
            have = 0;
        }
    }
    let mut req = agent(true).get(url);
    if have > 0 {
        req = req.set("Range", &format!("bytes={have}-"));
        progress(format!("Continuing the {label} download…"));
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(416, _)) if have > 0 => {
            // Already complete.
            return finish_download(&tmp, to, expected, label);
        }
        Err(e) => return Err(format!("Download failed ({label}): {e}")),
    };
    let resumed = resp.status() == 206;
    if !resumed {
        have = 0;
    }
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).map(|n| n + have).unwrap_or(0);
    if let Some(free) = crate::winapi::free_bytes(to) {
        let need = total.saturating_sub(have) + 50_000_000;
        if total > 0 && free < need {
            return Err(format!(
                "Not enough free disk space for the {label}: it needs about {:.1} GB and this PC has {:.1} GB free.",
                need as f64 / 1e9,
                free as f64 / 1e9
            ));
        }
    }
    let mut file = std::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(&tmp).map_err(|e| e.to_string())?;
    if resumed {
        file.seek(std::io::SeekFrom::End(0)).map_err(|e| e.to_string())?;
    }
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut done: u64 = have;
    let mut last_report = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Download interrupted ({label}): {e}. Press Download again to continue."))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if done - last_report > 2_000_000 {
            last_report = done;
            let mb = done as f64 / 1_048_576.0;
            if total > 0 {
                progress(format!("Downloading {label}… {:.0} of {:.0} MB", mb, total as f64 / 1_048_576.0));
            } else {
                progress(format!("Downloading {label}… {mb:.0} MB"));
            }
        }
    }
    drop(file);
    finish_download(&tmp, to, expected, label)
}

fn finish_download(tmp: &Path, to: &Path, expected: Option<(String, u64)>, label: &str) -> Result<(), String> {
    if let Some((sha, _)) = expected {
        let got = sha256_file(tmp)?;
        if got != sha {
            let _ = std::fs::remove_file(tmp);
            return Err(format!("The {label} download was damaged (its fingerprint didn't match), so it was removed. Press Download to try again."));
        }
    }
    std::fs::rename(tmp, to).map_err(|e| e.to_string())
}

fn asset_url_matching(pred: impl Fn(&str) -> bool) -> Result<(String, String), String> {
    let mut req = agent(true).get(RELEASES_URL);
    if let Ok(t) = std::env::var("GITHUB_TOKEN") {
        req = req.set("Authorization", &format!("Bearer {}", t.trim()));
    }
    let v: serde_json::Value = req.call().map_err(|e| format!("Couldn't reach GitHub: {e}"))?.into_json().map_err(|e| e.to_string())?;
    for rel in v.as_array().into_iter().flatten() {
        for a in rel["assets"].as_array().into_iter().flatten() {
            let name = a["name"].as_str().unwrap_or("");
            if pred(name) {
                if let Some(u) = a["browser_download_url"].as_str() {
                    return Ok((name.to_string(), u.to_string()));
                }
            }
        }
    }
    Err("No matching Whisper program in recent whisper.cpp releases".into())
}

fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    let f = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    if archive.extension().map(|e| e == "zip").unwrap_or(false) {
        let mut z = zip::ZipArchive::new(f).map_err(|e| format!("Bad zip: {e}"))?;
        z.extract(to).map_err(|e| format!("Couldn't unpack: {e}"))?;
    } else {
        tar::Archive::new(flate2::read::GzDecoder::new(f)).unpack(to).map_err(|e| format!("Couldn't unpack: {e}"))?;
    }
    Ok(())
}

/// Download the program and the default model. `progress` gets short status lines.
pub fn install(progress: &dyn Fn(String)) -> Result<(), String> {
    install_with(MODEL_FILE, progress)
}

/// The address a model downloads from.
pub fn model_url(file: &str) -> String {
    match catalogue(file) {
        Some(m) if !m.url.is_empty() => m.url.to_string(),
        _ => format!("{MODEL_BASE_URL}{file}"),
    }
}

/// Download the program (if needed) and the chosen model.
pub fn install_with(chosen: &str, progress: &dyn Fn(String)) -> Result<(), String> {
    let file = model_file(chosen);
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    if !model_path_for(&file).is_file() {
        if catalogue(&file).is_none() && !file.starts_with("ggml-") {
            return Err(format!("{file} isn't in a models folder. Add it with “Use a model file”, or pick one from the list."));
        }
        download(&model_url(&file), &dir().join(&file), "speech model", progress)?;
    }
    if program_path().is_none() {
        let Some(asset) = asset() else {
            return Err("The speech model is downloaded. On a Mac, install the Whisper program once with \
                        Homebrew: open Terminal and run  brew install whisper-cpp  — then press Test."
                .into());
        };
        progress("Finding the latest Whisper program…".into());
        let (name, url) = asset_url_matching(|n| n == asset)?;
        let archive = dir().join(&name);
        download(&url, &archive, "Whisper program", progress)?;
        progress("Unpacking…".into());
        unpack(&archive, &dir().join("bin"))?;
        let _ = std::fs::remove_file(&archive);
        if program_path().is_none() {
            return Err(format!("The download didn't contain {PROGRAM}"));
        }
    }
    progress("✔ Whisper is ready on this PC".into());
    Ok(())
}

/// Windows x64 with an NVIDIA card: the CUDA build of the Whisper program (about 500 MB with its
/// libraries). It runs as its own process; if it fails, the normal build is used.
pub fn install_gpu(progress: &dyn Fn(String)) -> Result<(), String> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err("The graphics-card version is for Windows PCs with an NVIDIA card.".into());
    }
    progress("Finding the NVIDIA version of Whisper…".into());
    let (name, url) = asset_url_matching(|n| n.starts_with("whisper-cublas-") && n.ends_with("-bin-x64.zip"))?;
    let archive = dir().join(&name);
    download(&url, &archive, "Whisper for NVIDIA", progress)?;
    progress("Unpacking…".into());
    unpack(&archive, &dir().join("bin-gpu"))?;
    let _ = std::fs::remove_file(&archive);
    gpu_program_path().ok_or("The download didn't contain the Whisper program")?;
    progress("✔ The NVIDIA version is ready".into());
    Ok(())
}

/// "user/repo/file.bin" or a full Hugging Face address → downloaded into the models folder.
pub fn add_from_hugging_face(spec: &str, progress: &dyn Fn(String)) -> Result<String, String> {
    let s = spec.trim();
    let url = if s.starts_with("http") {
        s.replace("/blob/", "/resolve/")
    } else {
        let parts: Vec<&str> = s.splitn(3, '/').collect();
        if parts.len() < 3 {
            return Err("Write it as owner/repository/file.bin, or paste the file's address.".into());
        }
        format!("https://huggingface.co/{}/{}/resolve/main/{}", parts[0], parts[1], parts[2])
    };
    let file = url.rsplit('/').next().unwrap_or("model.bin").split('?').next().unwrap_or("model.bin").to_string();
    if !(file.ends_with(".bin") || file.ends_with(".gguf")) {
        return Err("That isn't a Whisper model file (.bin).".into());
    }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    // Reuse the Hugging Face cache when this file is already there.
    if let Some(cached) = hf_cache_file(&url, &file) {
        std::fs::copy(&cached, dir().join(&file)).map_err(|e| e.to_string())?;
        progress(format!("✔ {file} copied from the Hugging Face cache"));
        return Ok(file);
    }
    download(&url, &dir().join(&file), &file, progress)?;
    progress(format!("✔ {file} is ready"));
    Ok(file)
}

/// ~/.cache/huggingface/hub/models--owner--repo/snapshots/*/file
fn hf_cache_file(url: &str, file: &str) -> Option<PathBuf> {
    let path = url.split("huggingface.co/").nth(1)?;
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    let root = std::env::var_os("HF_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".cache").join("huggingface"))
        .join("hub")
        .join(format!("models--{owner}--{repo}"))
        .join("snapshots");
    for snap in std::fs::read_dir(root).ok()?.flatten() {
        let p = snap.path().join(file);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Copy a model file the person picked (any folder) into the models folder.
pub fn use_model_file(path: &Path) -> Result<String, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("No file")?;
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::copy(path, dir().join(&name)).map_err(|e| e.to_string())?;
    Ok(name)
}

/// How one recognition runs.
#[derive(Clone, Default)]
pub struct Opts {
    pub language: String,
    pub model: String,
    /// Greedy decoding instead of beam search.
    pub fast: bool,
    /// Speech in any language → English text.
    pub translate: bool,
    /// Priming terms (the vocabulary), so names and jargon are recognised.
    pub prompt: String,
    /// 0 = automatic.
    pub threads: u32,
    pub gpu: bool,
}

fn command(exe: &Path, o: &Opts, input: &Path) -> Result<Command, String> {
    let file = model_file(&o.model);
    if !model_installed(&file) {
        return Err("This Whisper model isn't downloaded yet. Open Settings and press Download.".into());
    }
    let threads = if o.threads > 0 {
        o.threads as usize
    } else {
        std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4)
    };
    // English-only models only understand English; others detect the language unless one is set.
    let lang = if english_only(&file) {
        "en".to_string()
    } else if o.language.trim().is_empty() {
        "auto".to_string()
    } else {
        o.language.trim().to_string()
    };
    let mut c = Command::new(exe);
    if let Some(d) = exe.parent() {
        c.current_dir(d);
        // The Linux download keeps its shared libraries next to the program.
        if cfg!(target_os = "linux") {
            let old = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
            c.env("LD_LIBRARY_PATH", if old.is_empty() { d.display().to_string() } else { format!("{}:{old}", d.display()) });
        }
    }
    c.arg("-m").arg(model_path_for(&file)).arg("-f").arg(input).args(["-np", "-l", &lang, "-t", &threads.to_string()]);
    if o.fast {
        c.args(["-bs", "1", "-bo", "1"]);
    }
    if o.translate && !english_only(&file) {
        c.arg("-tr");
    }
    if !o.prompt.trim().is_empty() {
        c.arg("--prompt").arg(o.prompt.trim().chars().take(400).collect::<String>());
    }
    Ok(c)
}

fn run_whisper(o: &Opts, input: &Path, extra: &[&str]) -> Result<String, String> {
    let cpu = program_path().ok_or("Whisper isn't downloaded yet. Open Settings and press Download.")?;
    if o.gpu {
        if let Some(gpu) = gpu_program_path() {
            let mut c = command(&gpu, o, input)?;
            c.args(extra);
            match cli::run_here(c, "") {
                Ok(s) => return Ok(s),
                Err(e) => crate::system::log(&format!("NVIDIA Whisper failed, using the processor build: {e}")),
            }
        }
    }
    let mut c = command(&cpu, o, input)?;
    c.args(extra);
    cli::run_here(c, "")
}

/// Recognise a 16 kHz WAV recording: through the Whisper server when it's running with this
/// model (no loading, so much quicker), otherwise by running Whisper once for this recording.
pub fn transcribe_opts(wav: &[u8], o: &Opts) -> Result<String, String> {
    if let Some(text) = server_transcribe(wav, o) {
        return Ok(text);
    }
    let wav_path = cli::temp_path("wav");
    std::fs::write(&wav_path, wav).map_err(|e| e.to_string())?;
    let r = run_whisper(o, &wav_path, &["-nt"]);
    let _ = std::fs::remove_file(&wav_path);
    // Next time the server will be ready.
    ensure_server(o);
    r.map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "))
}

// ---------------------------------------------------------------- Whisper kept loaded

const SERVER: &str = if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" };

struct ServerProc {
    child: std::process::Child,
    port: u16,
    key: String,
    ready: Arc<AtomicBool>,
}

static SERVER_PROC: Mutex<Option<ServerProc>> = Mutex::new(None);
static KEEP_LOADED: AtomicBool = AtomicBool::new(true);

/// Settings → Speech → keep the speech model ready. Off stops the server.
pub fn set_keep_loaded(on: bool) {
    KEEP_LOADED.store(on, Ordering::Relaxed);
    if !on {
        stop_server();
    }
}

fn threads_for(o: &Opts) -> usize {
    if o.threads > 0 {
        o.threads as usize
    } else {
        std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4)
    }
}

fn language_for(o: &Opts) -> String {
    let file = model_file(&o.model);
    if english_only(&file) {
        "en".into()
    } else if o.language.trim().is_empty() {
        "auto".into()
    } else {
        o.language.trim().to_string()
    }
}

fn server_program(gpu: bool) -> Option<PathBuf> {
    let cli = if gpu { gpu_program_path()? } else { program_path()? };
    let p = cli.parent()?.join(SERVER);
    p.is_file().then_some(p)
}

/// What a running server was started with; another model or language needs a new one.
fn server_key(o: &Opts) -> String {
    let gpu = o.gpu && gpu_program_path().is_some();
    format!("{gpu}|{}|{}|{}|{}", model_path_for(&model_file(&o.model)).display(), threads_for(o), language_for(o), o.translate && !english_only(&model_file(&o.model)))
}

/// Start Whisper's server with this model in the background (or restart it for another model),
/// returning at once. It stays loaded between dictations and ends with QuietFlow.
pub fn ensure_server(o: &Opts) {
    if !KEEP_LOADED.load(Ordering::Relaxed) || !model_installed(&model_file(&o.model)) {
        return;
    }
    let key = server_key(o);
    let mut g = SERVER_PROC.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = g.as_mut() {
        let alive = matches!(s.child.try_wait(), Ok(None));
        if alive && s.key == key {
            return;
        }
        let _ = s.child.kill();
        let _ = s.child.wait();
        *g = None;
    }
    let gpu = o.gpu && gpu_program_path().is_some();
    let Some(exe) = server_program(gpu).or_else(|| server_program(false)) else { return };
    let Some(port) = std::net::TcpListener::bind("127.0.0.1:0").ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()) else { return };
    let file = model_file(&o.model);
    let mut c = Command::new(&exe);
    if let Some(d) = exe.parent() {
        c.current_dir(d);
        if cfg!(target_os = "linux") {
            let old = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
            c.env("LD_LIBRARY_PATH", if old.is_empty() { d.display().to_string() } else { format!("{}:{old}", d.display()) });
        }
    }
    c.arg("-m")
        .arg(model_path_for(&file))
        .args(["--host", "127.0.0.1", "--port", &port.to_string(), "-t", &threads_for(o).to_string(), "-l", &language_for(o)]);
    if o.translate && !english_only(&file) {
        c.arg("-tr");
    }
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let Ok(child) = c.spawn() else { return };
    tie_to_this_program(&child);
    let ready = Arc::new(AtomicBool::new(false));
    *g = Some(ServerProc { child, port, key, ready: ready.clone() });
    drop(g);
    // It answers once the model is loaded (seconds for big models).
    std::thread::spawn(move || {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(2)).build();
        for _ in 0..600 {
            std::thread::sleep(Duration::from_millis(200));
            if agent.get(&format!("http://127.0.0.1:{port}/")).call().is_ok() {
                ready.store(true, Ordering::Relaxed);
                crate::system::debug("Whisper is loaded and ready");
                return;
            }
            let gone = SERVER_PROC.lock().map(|g| g.as_ref().map(|s| s.port != port).unwrap_or(true)).unwrap_or(true);
            if gone {
                return;
            }
        }
    });
}

pub fn stop_server() {
    if let Ok(mut g) = SERVER_PROC.lock() {
        if let Some(mut s) = g.take() {
            let _ = s.child.kill();
            let _ = s.child.wait();
        }
    }
}

/// Is the kept-loaded Whisper ready to answer?
pub fn server_ready() -> bool {
    SERVER_PROC.lock().map(|g| g.as_ref().map(|s| s.ready.load(Ordering::Relaxed)).unwrap_or(false)).unwrap_or(false)
}

/// The recording through the running server; None when it isn't ready for these options (or
/// fails, and is then stopped so the next one starts fresh).
pub fn server_transcribe(wav: &[u8], o: &Opts) -> Option<String> {
    let port = {
        let g = SERVER_PROC.lock().ok()?;
        let s = g.as_ref()?;
        if s.key != server_key(o) || !s.ready.load(Ordering::Relaxed) {
            return None;
        }
        s.port
    };
    let boundary = format!("----quietflow{}", std::process::id());
    let mut fields: Vec<(&str, &str)> = vec![("response_format", "json"), ("temperature", "0.0")];
    let lang = language_for(o);
    fields.push(("language", &lang));
    let prompt: String = o.prompt.trim().chars().take(400).collect();
    if !prompt.is_empty() {
        fields.push(("prompt", &prompt));
    }
    let body = crate::providers::multipart(&boundary, &fields, wav);
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(300)).build();
    let r = agent
        .post(&format!("http://127.0.0.1:{port}/inference"))
        .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
        .send_bytes(&body);
    let text = r.ok().and_then(|resp| resp.into_json::<serde_json::Value>().ok()).and_then(|v| v["text"].as_str().map(String::from));
    match text {
        Some(t) => Some(t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")),
        None => {
            crate::system::log("Whisper server didn't answer; running Whisper directly instead");
            stop_server();
            None
        }
    }
}

/// The server ends when QuietFlow does, even if QuietFlow is closed abruptly (Windows: a job
/// object that closes its processes with it; elsewhere QuietFlow stops it on exit).
#[cfg(windows)]
fn tie_to_this_program(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    struct BasicLimit {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }
    #[repr(C)]
    struct ExtendedLimit {
        basic: BasicLimit,
        io: [u64; 6],
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attributes: *mut core::ffi::c_void, name: *const u16) -> isize;
        fn SetInformationJobObject(job: isize, class: i32, info: *const core::ffi::c_void, length: u32) -> i32;
        fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
    }
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const EXTENDED_LIMIT_INFORMATION: i32 = 9;
    static JOB: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let j = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
        if j != 0 {
            let mut info: ExtendedLimit = std::mem::zeroed();
            info.basic.limit_flags = KILL_ON_JOB_CLOSE;
            SetInformationJobObject(j, EXTENDED_LIMIT_INFORMATION, &info as *const ExtendedLimit as *const _, std::mem::size_of::<ExtendedLimit>() as u32);
        }
        j
    });
    if job != 0 {
        unsafe {
            AssignProcessToJobObject(job, child.as_raw_handle() as isize);
        }
    }
}

#[cfg(not(windows))]
fn tie_to_this_program(_child: &std::process::Child) {}

/// `fast` uses greedy decoding (`-bs 1 -bo 1`) instead of the default beam search.
pub fn transcribe(wav: &[u8], language: &str, chosen: &str, fast: bool) -> Result<String, String> {
    transcribe_opts(wav, &Opts { language: language.into(), model: chosen.into(), fast, ..Default::default() })
}

/// Any audio or video file → a 16 kHz mono WAV in the temp folder. WAV is read directly; other
/// formats go through ffmpeg when it is installed (whisper.cpp also reads MP3, FLAC and OGG itself).
pub fn to_wav(path: &Path) -> Result<PathBuf, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let out = cli::temp_path("wav");
    if ext == "wav" {
        let (s, rate) = crate::audio::read_wav(path)?;
        std::fs::write(&out, crate::audio::wav_bytes(&crate::audio::resample_16k(&s, rate))).map_err(|e| e.to_string())?;
        return Ok(out);
    }
    if let Some(ff) = cli::find_program("ffmpeg", "") {
        let mut c = Command::new(ff);
        c.args(["-y", "-loglevel", "error", "-i"]).arg(path).args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"]).arg(&out);
        cli::run_here(c, "")?;
        return Ok(out);
    }
    if matches!(ext.as_str(), "mp3" | "flac" | "ogg") {
        std::fs::copy(path, &out.with_extension(&ext)).map_err(|e| e.to_string())?;
        return Ok(out.with_extension(&ext));
    }
    Err(format!("Reading .{ext} files needs ffmpeg. Install it (ffmpeg.org) and try again, or use a WAV or MP3 file."))
}

/// One piece of a transcript with its time in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub start: f32,
    pub end: f32,
    pub text: String,
}

/// Recognise a file with timings (whisper.cpp's JSON output).
pub fn segments(path: &Path, o: &Opts) -> Result<Vec<Segment>, String> {
    let wav = to_wav(path)?;
    let base = cli::temp_path("seg");
    let base_s = base.display().to_string();
    let r = run_whisper(o, &wav, &["-oj", "-of", &base_s]);
    let _ = std::fs::remove_file(&wav);
    r?;
    let json_path = PathBuf::from(format!("{base_s}.json"));
    let text = std::fs::read_to_string(&json_path).map_err(|e| format!("Whisper gave no timings: {e}"))?;
    let _ = std::fs::remove_file(&json_path);
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(v["transcription"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let t = s["text"].as_str()?.trim().to_string();
            if t.is_empty() {
                return None;
            }
            Some(Segment {
                start: s["offsets"]["from"].as_f64().unwrap_or(0.0) as f32 / 1000.0,
                end: s["offsets"]["to"].as_f64().unwrap_or(0.0) as f32 / 1000.0,
                text: t,
            })
        })
        .collect())
}

fn stamp(t: f32, comma: bool) -> String {
    let ms = (t * 1000.0).round() as u64;
    let (h, m, s, rest) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    format!("{h:02}:{m:02}:{s:02}{}{rest:03}", if comma { ',' } else { '.' })
}

/// Captions: "srt" or "vtt".
pub fn captions(segs: &[Segment], kind: &str) -> String {
    let mut out = String::new();
    if kind == "vtt" {
        out.push_str("WEBVTT\n\n");
    }
    for (i, s) in segs.iter().enumerate() {
        if kind == "srt" {
            out.push_str(&format!("{}\n", i + 1));
        }
        out.push_str(&format!("{} --> {}\n{}\n\n", stamp(s.start, kind == "srt"), stamp(s.end.max(s.start + 0.5), kind == "srt"), s.text));
    }
    out
}

/// Transcribe a file into "text", "srt", "vtt" or "json".
pub fn transcribe_file(path: &Path, o: &Opts, format: &str) -> Result<String, String> {
    let segs = segments(path, o)?;
    Ok(match format {
        "srt" | "vtt" => captions(&segs, format),
        "json" => serde_json::to_string_pretty(
            &segs.iter().map(|s| serde_json::json!({"start": s.start, "end": s.end, "text": s.text})).collect::<Vec<_>>(),
        )
        .unwrap_or_default(),
        _ => segs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_have_the_right_shape() {
        let segs = vec![Segment { start: 0.0, end: 1.5, text: "Hello".into() }, Segment { start: 61.25, end: 63.0, text: "there".into() }];
        let srt = captions(&segs, "srt");
        assert!(srt.starts_with("1\n00:00:00,000 --> 00:00:01,500\nHello"));
        assert!(srt.contains("2\n00:01:01,250 --> 00:01:03,000\nthere"));
        assert!(captions(&segs, "vtt").starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:01.500"));
    }

    #[test]
    fn catalogue_knows_languages() {
        assert!(english_only("ggml-base.en.bin"));
        assert!(!english_only("ggml-large-v3-turbo-q5_0.bin"));
        assert!(english_only(""));
        assert!(model_url("ggml-distil-large-v3.bin").contains("distil-whisper"));
    }
}
