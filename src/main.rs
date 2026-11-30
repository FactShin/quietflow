#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Windows-only helpers are unused on macOS/Linux.
#![cfg_attr(not(windows), allow(dead_code))]

mod api;
mod assistant;
mod audio;
mod bar;
mod cleanup;
mod cli;
mod controller;
mod hotkey;
mod icon_art;
mod keystore;
mod languages;
mod local_ai;
mod local_whisper;
mod mcp;
mod meetings;
mod pages;
mod prompt;
mod providers;
mod richtext;
mod secure;
mod settings_ui;
mod store;
mod sysaudio;
mod system;
mod theme;
mod ui;
mod winapi;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn arg_after(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// Talk to the running QuietFlow through its local API (for `--toggle`, `--status`…).
fn local_api(method: &str, path: &str) -> Result<String, String> {
    let s = store::Store::load();
    if !s.settings.api_on {
        return Err("Turn on the local API first: Settings → Integrations → Local API.".into());
    }
    let url = format!("http://127.0.0.1:{}{path}", s.settings.api_port);
    let req = ureq::request(method, &url).set("Authorization", &format!("Bearer {}", s.settings.api_token)).timeout(std::time::Duration::from_secs(10));
    let r = if method == "POST" { req.send_string("") } else { req.call() };
    match r {
        Ok(resp) => resp.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, resp)) => Err(format!("QuietFlow answered {code}: {}", resp.into_string().unwrap_or_default())),
        Err(_) => Err("QuietFlow isn't running (or its local API is off).".into()),
    }
}

fn finish(r: Result<String, String>) -> ! {
    match r {
        Ok(t) => {
            println!("{t}");
            std::process::exit(0)
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}

/// Transcribe any audio or video file with the configured speech service.
fn transcribe_path(path: &std::path::Path, format: &str) -> Result<String, String> {
    let s = store::Store::load();
    let st = &s.settings;
    if st.speech.preset == "local_whisper" && local_whisper::program_path().is_some() {
        let o = local_whisper::Opts {
            language: st.language.clone(),
            model: st.speech.model.clone(),
            translate: st.translate_english,
            threads: st.whisper_threads,
            gpu: st.whisper_gpu,
            prompt: s.dictionary.iter().take(40).cloned().collect::<Vec<_>>().join(", "),
            ..Default::default()
        };
        return local_whisper::transcribe_file(path, &o, format);
    }
    if format != "text" {
        return Err("Captions and timings need Whisper on this PC (Settings → Speech).".into());
    }
    let wav = local_whisper::to_wav(path)?;
    let (pcm, rate) = audio::read_wav(&wav)?;
    controller::recognise(st, &s.dictionary, &audio::resample_16k(&pcm, rate)).map(|r| r.0)
}

/// Command-line uses that don't open the window. Returns when the window should open.
fn command_line(args: &[String]) {
    let json = args.iter().any(|a| a == "--json");
    // `--mcp`: run as an MCP server for AI apps (no window).
    if args.iter().any(|a| a == "--mcp") {
        mcp::serve();
        std::process::exit(0);
    }
    // `--agent-done`: Claude Code's "Stop" hook; QuietFlow says the agent has finished.
    if args.iter().any(|a| a == "--agent-done") {
        mcp::agent_done();
        std::process::exit(0);
    }
    // `--toggle`, `--start`, `--stop`, `--cancel`: control the running QuietFlow.
    for (flag, path) in [("--toggle", "/toggle"), ("--start", "/start"), ("--stop", "/stop"), ("--cancel", "/cancel")] {
        if args.iter().any(|a| a == flag) {
            finish(local_api("POST", path).map(|t| if json { t } else { "OK".into() }));
        }
    }
    // `--status [--json]`
    if args.iter().any(|a| a == "--status") {
        finish(local_api("GET", "/status").map(|t| {
            if json {
                return t;
            }
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            let mut out = Vec::new();
            if let Some(o) = v.as_object() {
                for (k, val) in o {
                    out.push(format!("{k}: {}", val.as_str().map(String::from).unwrap_or_else(|| val.to_string())));
                }
            }
            out.join("\n")
        }));
    }
    // `--history [n] [--json]`
    if args.iter().any(|a| a == "--history") {
        let n = arg_after(args, "--history").and_then(|x| x.parse::<usize>().ok()).unwrap_or(10);
        finish(local_api("GET", &format!("/history?limit={n}")).or_else(|_| {
            let s = store::Store::load();
            Ok(serde_json::to_string_pretty(&s.history.iter().rev().take(n).map(|e| serde_json::json!({"ts": e.ts, "app": e.app, "text": e.text})).collect::<Vec<_>>()).unwrap_or_default())
        }));
    }
    // `--models [--json]`: the Whisper models and which are on this PC.
    if args.iter().any(|a| a == "--models") {
        let rows: Vec<serde_json::Value> = local_whisper::MODELS
            .iter()
            .map(|m| serde_json::json!({"file": m.file, "label": m.label, "mb": m.mb, "installed": local_whisper::model_installed(m.file), "english_only": m.english_only}))
            .collect();
        if json {
            finish(Ok(serde_json::to_string_pretty(&rows).unwrap_or_default()));
        }
        let lines: Vec<String> = local_whisper::MODELS.iter().map(|m| format!("{} {:<28} {:>5} MB  {}", if local_whisper::model_installed(m.file) { "✔" } else { " " }, m.file, m.mb, m.label)).collect();
        finish(Ok(lines.join("\n")));
    }
    // `--record [--seconds N] [--json]`: record from the microphone, then print the words.
    if args.iter().any(|a| a == "--record") {
        let secs = arg_after(args, "--seconds").and_then(|x| x.parse::<u64>().ok()).unwrap_or(10).clamp(1, 600);
        let s = store::Store::load();
        let mut mics = vec![s.settings.mic.clone()];
        mics.extend(s.settings.mic_order.iter().cloned());
        let rec = match audio::Recorder::start_ranked(&mics) {
            Ok(r) => r,
            Err(e) => finish(Err(e)),
        };
        eprintln!("Recording for {secs} seconds…");
        std::thread::sleep(std::time::Duration::from_secs(secs));
        let (pcm, rate) = rec.stop();
        let pcm = audio::resample_16k(&pcm, rate);
        let r = controller::recognise(&s.settings, &s.dictionary, &pcm).map(|r| r.0);
        finish(r.map(|t| if json { serde_json::json!({"text": t, "seconds": secs}).to_string() } else { t }));
    }
    // `--speech-speed <file.wav>`: time Whisper on this PC started for each recording against
    // Whisper kept loaded. Prints times and word counts only (never the words).
    if let Some(file) = arg_after(args, "--speech-speed") {
        let s = store::Store::load();
        let o = controller::whisper_opts(&s.settings);
        let (pcm, rate) = match audio::read_wav(std::path::Path::new(&file)) {
            Ok(x) => x,
            Err(e) => finish(Err(e)),
        };
        let wav = audio::wav_bytes(&audio::resample_16k(&pcm, rate));
        let words = |r: &Result<String, String>| r.as_ref().map(|t| t.split_whitespace().count()).unwrap_or(0);
        local_whisper::set_keep_loaded(false);
        let t0 = std::time::Instant::now();
        let once = local_whisper::transcribe_opts(&wav, &o);
        let once_s = t0.elapsed().as_secs_f32();
        if let Err(e) = &once {
            finish(Err(e.clone()));
        }
        local_whisper::set_keep_loaded(true);
        let t1 = std::time::Instant::now();
        local_whisper::ensure_server(&o);
        while !local_whisper::server_ready() && t1.elapsed() < std::time::Duration::from_secs(120) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let load_s = t1.elapsed().as_secs_f32();
        let mut kept = Vec::new();
        for _ in 0..2 {
            let t = std::time::Instant::now();
            let r = local_whisper::server_transcribe(&wav, &o).ok_or_else(|| "the kept-loaded Whisper didn't answer".to_string());
            kept.push((t.elapsed().as_secs_f32(), r));
        }
        local_whisper::stop_server();
        let same = kept.iter().all(|(_, r)| r.as_ref().ok().map(|t| t.split_whitespace().count()) == Some(words(&once)));
        let mut out = format!(
            "Recording: {:.1} s\nStarted for this recording: {once_s:.2} s ({} words)\nLoading the model once: {load_s:.2} s (ready: {})",
            pcm.len() as f32 / rate.max(1) as f32,
            words(&once),
            local_whisper::server_ready() || kept.iter().any(|k| k.1.is_ok())
        );
        for (i, (t, r)) in kept.iter().enumerate() {
            match r {
                Ok(_) => out.push_str(&format!("\nKept loaded, run {}: {t:.2} s ({} words)", i + 1, words(r))),
                Err(e) => out.push_str(&format!("\nKept loaded, run {}: failed ({e})", i + 1)),
            }
        }
        out.push_str(&format!("\nSame number of words: {same}"));
        finish(Ok(out));
    }
    // `--cleanup-test [--offline]`: run the cleanup test set (24 sentences in three groups).
    if args.iter().any(|a| a == "--cleanup-test") {
        let s = store::Store::load();
        let offline = args.iter().any(|a| a == "--offline");
        let r = cleanup::run_tests(&|said| {
            if offline {
                prompt::local_format(&cleanup::prepass(said, &cleanup::Opts::default()).text)
            } else {
                settings_ui::clean_one(&s.settings, said)
            }
        });
        for x in &r {
            println!("{} [{}] {}\n    → {}", if x.passed { "✔" } else if x.critical { "✗✗" } else { "✗" }, x.bucket, x.said, x.got);
        }
        println!("\n{}", cleanup::score_line(&r));
        std::process::exit(if r.iter().any(|x| x.critical) { 1 } else { 0 });
    }
    // `--write-icons <folder>`: save the icon as PNGs (16–1024) and a Windows .ico, for installers.
    if let Some(i) = args.iter().position(|a| a == "--write-icons") {
        let dir = PathBuf::from(args.get(i + 1).cloned().unwrap_or_else(|| "assets/icons".into()));
        write_icons(&dir);
        println!("icons written to {}", dir.display());
        std::process::exit(0);
    }
    // `--setup-local-whisper`: download the free on-PC speech model without opening the window.
    if args.iter().any(|a| a == "--setup-local-whisper") {
        let r = local_whisper::install(&|s| println!("{s}"));
        finish(r.map(|_| "Whisper is ready".to_string()));
    }
    // `--find-local-ai`: list the local AI apps that are running and their models (no window).
    if args.iter().any(|a| a == "--find-local-ai") {
        let found = local_ai::scan();
        if found.is_empty() {
            println!("No local AI app is running. Ollama installed: {}", local_ai::ollama_installed());
        }
        for f in found {
            println!("{} at {}: {}", f.name, f.base_url, if f.models.is_empty() { "no models yet".into() } else { f.models.join(", ") });
        }
        std::process::exit(0);
    }
    // `--ollama-pull <model>`: download a model into Ollama (installing/starting Ollama if needed).
    if let Some(i) = args.iter().position(|a| a == "--ollama-pull") {
        let model = args.get(i + 1).cloned().unwrap_or_else(|| local_ai::RECOMMENDED_MODEL.into());
        let r = local_ai::install_ollama(&|s| println!("{s}")).and_then(|_| local_ai::pull(local_ai::OLLAMA_API, &model, &|s| println!("{s}")));
        finish(r.map(|_| format!("{model} is ready")));
    }
    // `--transcribe <file> [--format text|srt|vtt|json]`: any audio or video file → text or captions.
    if let Some(file) = arg_after(args, "--transcribe") {
        let format = arg_after(args, "--format").unwrap_or_else(|| "text".into());
        finish(transcribe_path(std::path::Path::new(&file), &format));
    }
    // `--cleanup "<text>"`: run the configured AI cleanup on a sample and print the result.
    if let Some(i) = args.iter().position(|a| a == "--cleanup") {
        let mut s = store::Store::load();
        // QUIETFLOW_TEST_PRESET=<id> tries another cleanup service without changing saved settings.
        if let Ok(p) = std::env::var("QUIETFLOW_TEST_PRESET") {
            if let Some(pr) = store::CLEANUP_PRESETS.iter().find(|x| x.0 == p.trim()) {
                s.settings.cleanup = store::ServiceCfg { preset: pr.0.into(), base_url: pr.2.into(), model: pr.3.into(), api_key: String::new() };
            }
        }
        let sys = prompt::system(&s.settings.level, crate::store::DEFAULT_TONE, &s.dictionary, &s.snippets, "");
        let arg = args.get(i + 1).cloned().unwrap_or_default();
        // A path to a text file is read; anything else is used as the text itself.
        let raw = std::fs::read_to_string(&arg).unwrap_or(arg);
        let o = cleanup::Opts { replacements: &s.replacements, filters: &s.filters, dictionary: &s.dictionary, ..Default::default() };
        let text = cleanup::prepass(&raw, &o).text;
        if let Ok(sp) = std::env::var("QUIETFLOW_TEST_SPEED") {
            s.settings.speed = sp.trim().to_string();
        }
        // QUIETFLOW_TEST_PREWARM=1 starts the AI app first and waits 3 s, like a person talking,
        // then prints only the time from "words ready" to "answer".
        if std::env::var("QUIETFLOW_TEST_PREWARM").is_ok() && cli::Prepared::supported(&s.settings.cleanup.preset) {
            let prepared = cli::Prepared::start(&s.settings.cleanup, &sys, &s.settings.speed);
            let talk_secs: u64 = std::env::var("QUIETFLOW_TEST_PREWARM").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(3);
            std::thread::sleep(std::time::Duration::from_secs(talk_secs));
            let t0 = std::time::Instant::now();
            finish(prepared.and_then(|p| p.finish(&prompt::user(&text))).map(|t| format!("{}\nafter_talking_ms={}", prompt::tidy(&t), t0.elapsed().as_millis())));
        }
        match providers::chat(&s.settings.cleanup, &sys, &prompt::user(&text), &s.settings.speed) {
            Ok(t) => {
                let t = prompt::tidy(&t);
                if prompt::looks_broken(&text, &t) || cleanup::guard(&text, &t, &s.settings.level, &s.dictionary).is_err() {
                    eprintln!("(the AI's answer added or lost words, so the built-in tidy-up was used)");
                    finish(Ok(prompt::local_format(&text)));
                }
                finish(Ok(t));
            }
            Err(e) => finish(Err(e)),
        }
    }
}

fn write_icons(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    let mut frames = Vec::new();
    for s in [16u32, 24, 32, 48, 64, 128, 256, 512, 1024] {
        let px = icon_art::render_icon(s);
        let _ = image::save_buffer(dir.join(format!("{s}x{s}.png")), &px, s, s, image::ColorType::Rgba8);
        if s <= 256 {
            if let Ok(f) = image::codecs::ico::IcoFrame::as_png(&px, s, s, image::ExtendedColorType::Rgba8) {
                frames.push(f);
            }
        }
    }
    if let Ok(f) = std::fs::File::create(dir.join("quietflow.ico")) {
        let _ = image::codecs::ico::IcoEncoder::new(f).encode_images(&frames);
    }
    // Pictures for the Windows installer's pages (24-bit BMP, at 100% and 200% display scale):
    // a tall one beside the welcome and finish pages, a small one in the corner of the others.
    for (name, w, h, icon, tall) in [
        ("wizard-large.bmp", 164u32, 314u32, 96u32, true),
        ("wizard-large-2x.bmp", 328, 628, 192, true),
        ("wizard-small.bmp", 55, 55, 48, false),
        ("wizard-small-2x.bmp", 110, 110, 96, false),
    ] {
        let px = icon_art::render_icon(icon);
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        let (ox, oy) = ((w - icon) / 2, if tall { h * 2 / 5 - icon / 2 } else { (h - icon) / 2 });
        for y in 0..h {
            for x in 0..w {
                // Warm off-white, slightly darker towards the bottom on the tall picture.
                let t = if tall { y as f32 / h as f32 } else { 0.0 };
                let mut c = [250.0 - 11.0 * t, 248.0 - 13.0 * t, 245.0 - 16.0 * t];
                if x >= ox && x < ox + icon && y >= oy && y < oy + icon {
                    let i = (((y - oy) * icon + (x - ox)) * 4) as usize;
                    let a = px[i + 3] as f32 / 255.0;
                    for k in 0..3 {
                        c[k] = c[k] * (1.0 - a) + px[i + k] as f32 * a;
                    }
                }
                let j = ((y * w + x) * 3) as usize;
                for k in 0..3 {
                    rgb[j + k] = c[k].round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        let _ = image::save_buffer(dir.join(name), &rgb, w, h, image::ColorType::Rgb8);
    }
}

fn main() -> eframe::Result<()> {
    // If anything ever goes wrong, leave a note next to the settings instead of vanishing silently.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{} QuietFlow crashed: {info}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
        let path = store::data_path().with_file_name("crash.log");
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = std::io::Write::write_all(&mut f, msg.as_bytes());
        }
        system::log(&format!("crash: {info}"));
        eprintln!("{msg}");
    }));
    let args: Vec<String> = std::env::args().collect();
    // `--demo`: use a throw-away data file filled with made-up dictations (for the README's
    // screenshots), so the person's own history, vocabulary and keys are never shown or changed.
    // The window also names nothing from this computer (see `store::is_demo`).
    if args.iter().any(|a| a == "--demo") {
        let path = std::env::temp_dir().join("quietflow-demo").join("data.json");
        std::env::set_var("QUIETFLOW_DATA", &path);
        store::set_demo(true);
        store::Store::demo().save();
    }
    command_line(&args);

    let screenshot = arg_after(&args, "--screenshot").map(PathBuf::from);
    // Only one QuietFlow at a time: a newly opened (possibly newer) copy replaces an older one,
    // so an old version can't keep answering the shortcut. Not done for screenshots.
    if screenshot.is_none() && std::env::var_os("QUIETFLOW_DATA").is_none() {
        winapi::close_other_instances();
    }
    let page = arg_after(&args, "--page").unwrap_or_default();
    let tab = arg_after(&args, "--settings-tab").unwrap_or_default();
    let setup_local_ai = args.iter().any(|a| a == "--setup-local-ai");
    let store = Arc::new(Mutex::new(store::Store::load()));
    let (start_minimized, tray) = {
        let mut s = store.lock().unwrap();
        // Screenshots and the README's pictures skip the first-start window.
        if screenshot.is_some() {
            s.settings.onboarded = true;
        }
        // `--theme light|dark|system` for this run (pictures for the README).
        if let Some(t) = arg_after(&args, "--theme") {
            s.settings.theme = t;
        }
        let st = &s.settings;
        providers::set_lockdown(st.lockdown || system::policy().lockdown);
        providers::set_reasoning(&st.reasoning);
        local_whisper::set_models_folder(&st.models_folder);
        local_whisper::set_keep_loaded(st.keep_whisper_loaded);
        system::set_debug(st.debug_log);
        theme::set_dark(theme::resolve(&st.theme));
        (args.iter().any(|a| a == "--minimized") || st.start_minimized, st.tray_icon)
    };
    system::log(&format!("QuietFlow {} started", env!("CARGO_PKG_VERSION")));
    let live = Arc::new(Mutex::new(controller::Live::default()));

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("QuietFlow")
            .with_inner_size([1060.0, 720.0])
            .with_min_inner_size([820.0, 560.0])
            .with_drag_and_drop(true)
            .with_icon(std::sync::Arc::new(eframe::egui::IconData {
                rgba: icon_art::render_icon(64),
                width: 64,
                height: 64,
            })),
        ..Default::default()
    };

    eframe::run_native(
        "QuietFlow",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx.request_repaint());
            let tx = controller::spawn(store.clone(), live.clone(), wake.clone());
            let key_target: hotkey::Target<controller::Cmd> = Arc::new(Mutex::new(tx.clone()));
            if screenshot.is_none() {
                let w = wake.clone();
                hotkey::spawn(store.clone(), key_target.clone(), controller::Cmd::Key, move || w());
                if tray {
                    let w = wake.clone();
                    system::spawn_tray(move || w());
                }
                api::spawn(store.clone(), live.clone(), key_target.clone());
                assistant::spawn_scheduler(store.clone(), live.clone(), wake.clone());
                // Load Whisper now, so even the first dictation doesn't wait for it.
                {
                    let st = store.lock().unwrap().settings.clone();
                    if st.speech.preset == "local_whisper" && st.keep_whisper_loaded {
                        local_whisper::ensure_server(&controller::whisper_opts(&st));
                    }
                }
                // `--setup-local-ai` (the installer's option): install Ollama and a model now.
                if setup_local_ai {
                    let w = wake.clone();
                    local_ai::setup_in_background(store.clone(), move || w());
                } else if std::env::var_os("QUIETFLOW_DATA").is_none() {
                    // First start on this computer: make sure cleanup uses an AI that works here.
                    let (st, w) = (store.clone(), wake.clone());
                    std::thread::spawn(move || {
                        local_ai::first_start_check(&st);
                        w();
                    });
                }
            }
            Ok(Box::new(ui::QuietApp::new(store, live, tx, key_target, screenshot, start_minimized).with_page(&page).with_settings_tab(&tab)))
        }),
    )
}
