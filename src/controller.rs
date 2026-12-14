//! The dictation engine: runs in its own thread so it keeps working while the window is hidden.
//!
//! One recording at a time, in one of five modes (hotkey::Hold): dictate, Voice edit (rewrite the
//! selected text or write new text from a description), Ask (the assistant), dictate with cleanup
//! (when cleanup runs only on its own shortcut) and dictate into the Notepad. Each recording is
//! turned into text on a worker thread (pipeline below) and delivered back here.

use crate::audio::{self, Recorder};
use crate::cleanup;
use crate::cli::Prepared;
use crate::hotkey::{self, Hold, KeyEvent};
use crate::prompt;
use crate::providers;
use crate::store::{now, word_count, Entry, Note, Settings, Store, FAST_SKIP_WORDS};
use crate::winapi;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Whole recordings quieter than this are treated as silence.
pub const SILENCE_RMS: f32 = 0.002;
/// Long recordings are sent in pieces of this length so there is no length cap.
pub const CHUNK_SECS: usize = 600;
/// If the dictation engine hasn't checked in for this long it is treated as stopped and
/// restarted.
pub const KEEPALIVE_SECS: u64 = 10;
/// A cancelled recording can be brought back this long (bar: "Undo").
pub const UNDO_CANCEL_SECS: u64 = 5;
/// "Use original" stays on the bar this long after a cleaned-up paste.
pub const ORIGINAL_OFFER_SECS: u64 = 6;
/// Double-tap: the second tap must come this soon after the first.
pub const DOUBLE_TAP_MS: u64 = 380;
/// Double-tap: a third tap this soon after locking cancels.
pub const TRIPLE_TAP_MS: u64 = 650;
/// The bar warns this long before the maximum recording length.
pub const CUTOFF_WARNING_SECS: u64 = 30;

#[derive(Clone, Debug, PartialEq)]
pub enum BarAction {
    None,
    UndoCancel,
    UseOriginal,
    Retry(i64),
    Open,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Recording { since: Instant, locked: bool, mode: Hold },
    Processing { since: Instant, mode: Hold },
    Done { at: Instant, msg: String, action: BarAction },
    Failed { at: Instant, msg: String, action: BarAction },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToastKind {
    Info,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ToastAction {
    StartMeeting,
    OpenPage(&'static str),
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub at: Instant,
    pub text: String,
    pub kind: ToastKind,
    pub action: Option<(String, ToastAction)>,
}

/// An answer from the assistant, shown on its card.
#[derive(Clone, Debug)]
pub struct Answer {
    pub question: String,
    pub text: String,
    pub selection: Option<String>,
    pub hwnd: isize,
    pub exe: String,
    /// "Delete …?" waiting for a yes (by button or by asking "yes").
    pub confirm: Option<crate::assistant::Pending>,
    pub at: Instant,
}

/// The last text QuietFlow typed, for "Use original", "Before and after" and smart spacing.
#[derive(Clone, Debug, Default)]
pub struct LastDelivery {
    pub hwnd: isize,
    pub exe: String,
    pub at: Option<Instant>,
    /// What was said (or, for a rewrite, the text before it).
    pub before: String,
    /// What was typed.
    pub after: String,
    /// "cleanup", "transform" or "command".
    pub kind: String,
}

pub struct Live {
    /// Last time the engine's loop ran (the keep-alive).
    pub heartbeat: Instant,
    pub phase: Phase,
    pub level: f32,
    pub microphone: String,
    pub app: String,
    /// What the engine is doing while processing ("Transcribing…", "Tidying…").
    pub stage: String,
    pub last_error: Option<String>,
    /// The microphone is muted (Space held in hands-free).
    pub muted: bool,
    /// Live words while recording (optional).
    pub preview: String,
    /// "30 s left" before the maximum length.
    pub warn: Option<String>,
    pub answer: Option<Answer>,
    pub toasts: Vec<Toast>,
    pub last: LastDelivery,
    /// The window should open the before/after view.
    pub show_compare: bool,
    /// The window should come to the front.
    pub raise: bool,
    /// Recent events for the local API's live feed: (number, JSON).
    pub events: Vec<(u64, String)>,
    pub event_seq: u64,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            heartbeat: Instant::now(),
            phase: Phase::Idle,
            level: 0.0,
            microphone: String::new(),
            app: String::new(),
            stage: String::new(),
            last_error: None,
            muted: false,
            preview: String::new(),
            warn: None,
            answer: None,
            toasts: Vec::new(),
            last: LastDelivery::default(),
            show_compare: false,
            raise: false,
            events: Vec::new(),
            event_seq: 0,
        }
    }
}

impl Live {
    pub fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toasts.push(Toast { at: Instant::now(), text: text.into(), kind, action: None });
        if self.toasts.len() > 6 {
            self.toasts.remove(0);
        }
    }

    pub fn toast_with(&mut self, kind: ToastKind, text: impl Into<String>, label: &str, action: ToastAction) {
        self.toasts.push(Toast { at: Instant::now(), text: text.into(), kind, action: Some((label.to_string(), action)) });
    }

    /// An event for the local API's live feed.
    pub fn event(&mut self, v: serde_json::Value) {
        self.event_seq += 1;
        self.events.push((self.event_seq, v.to_string()));
        if self.events.len() > 100 {
            self.events.remove(0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ApiCmd {
    Start,
    Stop,
    Toggle,
    Cancel,
}

pub enum Cmd {
    Key(KeyEvent),
    /// Clicks on the floating bar.
    UiStart,
    UiStop,
    UiCancel,
    UiAction(BarAction),
    /// Start a recording in a given mode (tray, the Notepad page…).
    UiStartMode(Hold),
    Api(ApiCmd),
    /// Transcribe a saved recording again (history: retry, recover a cancelled one).
    Retry(i64),
    /// Answer the confirmation on the assistant's card.
    Confirm(bool),
    Finished(Box<Outcome>),
}

/// What a recording turned into.
#[derive(Clone, Debug)]
pub enum Kind {
    /// Text to type into the app.
    Type,
    /// A new Notepad note.
    Note,
    /// The assistant's answer.
    Answer { question: String, answer: String, selection: Option<String>, confirm: Option<crate::assistant::Pending> },
    /// Something done (web search opened, app opened, nothing heard).
    Done(String),
    /// Transcription failed; the recording is kept for Retry.
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub raw: String,
    pub text: String,
    /// Text that was replaced (Voice edit, rewrites) for "Use original".
    pub before: String,
    pub secs: f32,
    pub ms: u64,
    /// Of `ms`: speech to words, and the AI's cleanup.
    pub speech_ms: u64,
    pub polish_ms: u64,
    pub warning: Option<String>,
    pub audio: String,
    pub press_enter: bool,
    pub mode: Hold,
    pub kind: Kind,
    pub retry_of: Option<i64>,
    /// "cleanup", "transform" or "command".
    pub label: String,
    /// Where the text goes.
    pub target: Target,
}

#[derive(Clone, Default, Debug)]
pub struct Target {
    pub hwnd: isize,
    pub exe: String,
    pub app: String,
    pub title: String,
    pub category: usize,
}

impl Target {
    pub fn foreground() -> Self {
        let hwnd = winapi::foreground();
        let (exe, title) = winapi::window_info(hwnd);
        let app = exe.trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
        Target { hwnd, exe: exe.clone(), app: if app.is_empty() { title.clone() } else { app }, category: prompt::category(&exe, &title), title }
    }
}

struct Cancelled {
    samples: Vec<f32>,
    rate: u32,
    target: Target,
    mode: Hold,
    at: Instant,
    entry_ts: Option<i64>,
}

struct Session {
    rec: Option<Recorder>,
    prepared: Option<Prepared>,
    target: Target,
    mode: Hold,
    /// Double-tap: the first tap's time, while waiting for the second.
    pending_tap: Option<Instant>,
    lock_at: Option<Instant>,
    cancelled: Option<Cancelled>,
    duck: Option<crate::sysaudio::Saved>,
    preview_busy: Arc<AtomicBool>,
    last_preview: Instant,
    voiced: bool,
    quiet_since: Option<Instant>,
}

fn settings_of(store: &Arc<Mutex<Store>>) -> Settings {
    store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone()
}

pub fn spawn(store: Arc<Mutex<Store>>, live: Arc<Mutex<Live>>, wake: Arc<dyn Fn() + Send + Sync>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    let tx_back = tx.clone();
    std::thread::spawn(move || {
        let mut s = Session {
            rec: None,
            prepared: None,
            target: Target::default(),
            mode: Hold::Dictate,
            pending_tap: None,
            lock_at: None,
            cancelled: None,
            duck: None,
            preview_busy: Arc::new(AtomicBool::new(false)),
            last_preview: Instant::now(),
            voiced: false,
            quiet_since: None,
        };
        loop {
            let msg = rx.recv_timeout(Duration::from_millis(33));
            let phase = live.lock().unwrap_or_else(|e| e.into_inner()).phase.clone();
            let can_start = matches!(phase, Phase::Idle | Phase::Done { .. } | Phase::Failed { .. });
            let recording = matches!(phase, Phase::Recording { .. });
            match msg {
                Ok(Cmd::Key(k)) => {
                    on_key(k, &phase, can_start, &store, &live, &mut s, &tx_back, &wake);
                    wake();
                }
                Ok(Cmd::UiStart) => {
                    if can_start {
                        start(&store, &live, &mut s, Hold::Dictate, true);
                    }
                    wake();
                }
                Ok(Cmd::UiStartMode(h)) => {
                    if can_start {
                        start(&store, &live, &mut s, h, true);
                    }
                    wake();
                }
                Ok(Cmd::UiStop) => {
                    if recording {
                        finish(&store, &live, &mut s, &tx_back, &wake);
                    }
                    wake();
                }
                Ok(Cmd::UiCancel) => {
                    if recording {
                        cancel(&store, &live, &mut s);
                    }
                    wake();
                }
                Ok(Cmd::Api(a)) => {
                    match a {
                        ApiCmd::Start if can_start => start(&store, &live, &mut s, Hold::Dictate, true),
                        ApiCmd::Stop if recording => finish(&store, &live, &mut s, &tx_back, &wake),
                        ApiCmd::Cancel if recording => cancel(&store, &live, &mut s),
                        ApiCmd::Toggle if recording => finish(&store, &live, &mut s, &tx_back, &wake),
                        ApiCmd::Toggle if can_start => start(&store, &live, &mut s, Hold::Dictate, true),
                        _ => {}
                    }
                    wake();
                }
                Ok(Cmd::UiAction(a)) => {
                    on_bar_action(a, &store, &live, &mut s, &tx_back, &wake);
                    wake();
                }
                Ok(Cmd::Retry(ts)) => {
                    if can_start {
                        retry_entry(ts, &store, &live, &tx_back, &wake);
                    } else {
                        live.lock().unwrap().toast(ToastKind::Info, "Finish the current dictation before retrying.");
                    }
                    wake();
                }
                Ok(Cmd::Confirm(yes)) => {
                    let pending = live.lock().unwrap().answer.as_mut().and_then(|a| a.confirm.take());
                    if let Some(p) = pending {
                        let msg = if yes { crate::assistant::confirm(&store, &p) } else { "Okay, nothing was deleted.".into() };
                        if let Some(a) = live.lock().unwrap().answer.as_mut() {
                            a.text = msg;
                        }
                    }
                    wake();
                }
                Ok(Cmd::Finished(o)) => {
                    deliver(&store, &live, &mut s, *o, &tx_back, &wake);
                    wake();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            tick(&store, &live, &mut s, &tx_back, &wake);
        }
    });
    tx
}

/// Every loop: the keep-alive, the level meter, live words, length limits, auto-stop on silence,
/// the double-tap window, and clearing old messages.
fn tick(store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, s: &mut Session, tx: &Sender<Cmd>, wake: &Arc<dyn Fn() + Send + Sync>) {
    let mut l = live.lock().unwrap_or_else(|e| e.into_inner());
    l.heartbeat = Instant::now();
    let Some(r) = &s.rec else {
        let clear = match &l.phase {
            Phase::Done { at, action, .. } => {
                let keep = match action {
                    BarAction::UndoCancel => UNDO_CANCEL_SECS * 1000,
                    BarAction::UseOriginal => ORIGINAL_OFFER_SECS * 1000,
                    _ => 1800,
                };
                at.elapsed() > Duration::from_millis(keep)
            }
            Phase::Failed { at, action, .. } => at.elapsed() > Duration::from_secs(if matches!(action, BarAction::Retry(_)) { 10 } else { 5 }),
            _ => false,
        };
        if clear {
            l.phase = Phase::Idle;
            drop(l);
            wake();
        }
        return;
    };
    if l.warn.as_deref() != Some("mic stopped") {
        if let Some(error) = r.stream_error() {
            l.warn = Some("mic stopped".into());
            l.last_error = Some(format!("Microphone stopped ({error}). Finish to use the audio already captured, then check Settings → General → Microphone."));
        }
    }
    l.level = r.level();
    let level = l.level;
    let Phase::Recording { since, locked, .. } = l.phase.clone() else {
        drop(l);
        return;
    };
    drop(l);
    wake();
    let st = settings_of(store);
    // Double-tap: a single short tap that wasn't followed by a second one is thrown away.
    if let Some(t) = s.pending_tap {
        if t.elapsed() > Duration::from_millis(DOUBLE_TAP_MS) {
            s.pending_tap = None;
            discard(live, s);
            return;
        }
    }
    // Maximum length, with a warning first.
    if st.max_minutes > 0 {
        let max = Duration::from_secs(st.max_minutes as u64 * 60);
        let left = max.saturating_sub(since.elapsed());
        let mut l = live.lock().unwrap();
        if left.as_secs() <= CUTOFF_WARNING_SECS && l.warn.is_none() {
            l.warn = Some(format!("{} s left", left.as_secs().max(1)));
            l.toast(ToastKind::Info, format!("Recording stops in {} seconds (longest recording: {} min).", left.as_secs(), st.max_minutes));
        } else if l.warn.is_some() && l.warn.as_deref() != Some("mic stopped") {
            l.warn = Some(format!("{} s left", left.as_secs()));
        }
        drop(l);
        if left.is_zero() {
            finish(store, live, s, tx, wake);
            return;
        }
    }
    // Hands-free stops by itself after some silence (record until silence).
    if locked && st.silence_stop_secs > 0.0 {
        if level > 0.02 {
            s.voiced = true;
            s.quiet_since = None;
        } else if s.voiced {
            let q = *s.quiet_since.get_or_insert_with(Instant::now);
            if q.elapsed().as_secs_f32() > st.silence_stop_secs {
                finish(store, live, s, tx, wake);
                return;
            }
        }
    }
    // Live words in the bar (Whisper on this PC).
    if st.live_preview
        && st.speech.preset == "local_whisper"
        && s.last_preview.elapsed() > Duration::from_millis(2200)
        && !s.preview_busy.load(Ordering::Relaxed)
    {
        s.last_preview = Instant::now();
        if let Some(r) = &s.rec {
            let snap = r.snapshot();
            let rate = r.rate;
            let busy = s.preview_busy.clone();
            let (live, wake) = (live.clone(), wake.clone());
            busy.store(true, Ordering::Relaxed);
            std::thread::spawn(move || {
                let pcm = audio::resample_16k(&snap, rate);
                let tail = &pcm[pcm.len().saturating_sub(audio::RATE as usize * 12)..];
                if audio::rms(tail) > SILENCE_RMS {
                    let o = crate::local_whisper::Opts { language: st.language.clone(), model: st.speech.model.clone(), fast: true, ..Default::default() };
                    if let Ok(t) = crate::local_whisper::transcribe_opts(&audio::wav_bytes(tail), &o) {
                        let words: Vec<&str> = t.split_whitespace().collect();
                        let shown = words[words.len().saturating_sub(9)..].join(" ");
                        live.lock().unwrap().preview = shown;
                        wake();
                    }
                }
                busy.store(false, Ordering::Relaxed);
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn on_key(k: KeyEvent, phase: &Phase, can_start: bool, store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, s: &mut Session, tx: &Sender<Cmd>, wake: &Arc<dyn Fn() + Send + Sync>) {
    let st = settings_of(store);
    match (k, phase) {
        (KeyEvent::Down(h), Phase::Recording { locked: true, .. }) => {
            // A tap while hands-free: stop (or, double-tap mode, a quick third tap cancels).
            let third = st.press_mode == "double_tap" && s.lock_at.map(|t| t.elapsed() < Duration::from_millis(TRIPLE_TAP_MS)).unwrap_or(false);
            let _ = h;
            if third {
                cancel(store, live, s);
            } else {
                finish(store, live, s, tx, wake);
            }
        }
        (KeyEvent::Down(_), Phase::Recording { locked: false, since, mode }) if s.pending_tap.is_some() => {
            // Double-tap: the second tap locks hands-free.
            s.pending_tap = None;
            lock(live, s, *since, *mode);
        }
        (KeyEvent::Down(h), _) if can_start => {
            if crate::meetings::is_recording() && st.meeting_block_dictation && h != Hold::Ask {
                live.lock().unwrap().toast(ToastKind::Info, "Dictation is paused while a meeting is being recorded.");
                return;
            }
            start(store, live, s, h, false);
        }
        (KeyEvent::Up(_, ms), Phase::Recording { locked: false, since, mode }) => {
            let tap = ms < hotkey::TAP_MS;
            match st.press_mode.as_str() {
                "hold_or_tap" if tap => lock(live, s, *since, *mode),
                "double_tap" if tap => s.pending_tap = Some(Instant::now()),
                _ => finish(store, live, s, tx, wake),
            }
        }
        (KeyEvent::Switch(h), Phase::Recording { since, locked, .. }) => {
            s.mode = h;
            live.lock().unwrap().phase = Phase::Recording { since: *since, locked: *locked, mode: h };
        }
        (KeyEvent::HandsFree, _) if can_start => {
            if crate::meetings::is_recording() && st.meeting_block_dictation {
                live.lock().unwrap().toast(ToastKind::Info, "Dictation is paused while a meeting is being recorded.");
                return;
            }
            start(store, live, s, Hold::Dictate, true);
        }
        (KeyEvent::HandsFree, Phase::Recording { since, locked: false, mode }) => lock(live, s, *since, *mode),
        (KeyEvent::HandsFree, Phase::Recording { locked: true, .. }) => finish(store, live, s, tx, wake),
        (KeyEvent::Space(down), Phase::Recording { locked: true, .. }) => {
            if let Some(r) = &s.rec {
                r.muted.store(down, Ordering::Relaxed);
            }
            live.lock().unwrap().muted = down;
        }
        (KeyEvent::Escape, Phase::Recording { .. }) => cancel(store, live, s),
        // Don't replace an active recording or processing phase with an unrelated action.
        (KeyEvent::PasteLast | KeyEvent::PasteRaw | KeyEvent::CopyLast | KeyEvent::Transform(_), _) if !can_start => {}
        (KeyEvent::PasteLast, _) | (KeyEvent::PasteRaw, _) => {
            let raw = k == KeyEvent::PasteRaw;
            let last = store.lock().unwrap().history.iter().find(|e| !e.dismissed && !e.failed).map(|e| if raw { e.raw.clone() } else { e.text.clone() });
            if let Some(t) = last.filter(|t| !t.is_empty()) {
                let fg = Target::foreground();
                if let Err(e) = paste(fg.hwnd, &fg.exe, &t, &paste_opts(&st)) {
                    let mut l = live.lock().unwrap();
                    l.phase = paste_failure(&e);
                    l.last_error = Some(e);
                } else if raw {
                    live.lock().unwrap().phase = Phase::Done { at: Instant::now(), msg: "Pasted what you said".into(), action: BarAction::None };
                }
            }
        }
        (KeyEvent::CopyLast, _) => {
            let last = store.lock().unwrap().history.iter().find(|e| !e.dismissed && !e.failed).map(|e| e.text.clone());
            if let Some(t) = last {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(t);
                }
                live.lock().unwrap().phase = Phase::Done { at: Instant::now(), msg: "Copied".into(), action: BarAction::None };
            }
        }
        (KeyEvent::BeforeAfter, _) => {
            let mut l = live.lock().unwrap();
            l.show_compare = true;
            l.raise = true;
        }
        (KeyEvent::TogglePause, _) => {
            let paused = {
                let mut st = store.lock().unwrap();
                st.settings.paused = !st.settings.paused;
                st.save();
                st.settings.paused
            };
            live.lock().unwrap().toast(ToastKind::Info, if paused { "QuietFlow is paused. Press the shortcut again to resume." } else { "QuietFlow is on again." });
        }
        (KeyEvent::NextLanguage, _) => {
            let name = {
                let mut st = store.lock().unwrap();
                let mut list = st.settings.languages.clone();
                list.insert(0, String::new());
                let cur = list.iter().position(|l| *l == st.settings.language).unwrap_or(0);
                let next = list[(cur + 1) % list.len()].clone();
                st.settings.language = next.clone();
                st.save();
                next
            };
            let label = if name.is_empty() { "detect automatically".to_string() } else { crate::languages::name(&name).to_string() };
            live.lock().unwrap().toast(ToastKind::Info, format!("Speech language: {label}"));
        }
        (KeyEvent::Bookmark, _) => {
            let msg = crate::meetings::bookmark_now("Bookmark");
            live.lock().unwrap().toast(ToastKind::Info, msg);
        }
        (KeyEvent::Transform(i), _) => run_transform(i, store, live, tx, wake),
        _ => {}
    }
}

fn lock(live: &Arc<Mutex<Live>>, s: &mut Session, since: Instant, mode: Hold) {
    s.lock_at = Some(Instant::now());
    live.lock().unwrap().phase = Phase::Recording { since, locked: true, mode };
    hotkey::set_session(true, true);
}

fn paste_opts(st: &Settings) -> PasteOpts {
    PasteOpts { restore: st.restore_clipboard, rich: st.keep_rich_clipboard, restore_ms: st.restore_ms as u64 }
}

fn start(store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, s: &mut Session, mode: Hold, locked: bool) {
    s.target = Target::foreground();
    s.mode = mode;
    s.pending_tap = None;
    s.lock_at = if locked { Some(Instant::now()) } else { None };
    s.voiced = false;
    s.quiet_since = None;
    s.last_preview = Instant::now();
    let (settings, dict, snippets) = {
        let st = store.lock().unwrap();
        (st.settings.clone(), st.dictionary.clone(), st.snippets.clone())
    };
    let mut mics = vec![settings.mic.clone()];
    mics.extend(settings.mic_order.iter().cloned());
    match Recorder::start_ranked(&mics) {
        Ok(r) => {
            let mut l = live.lock().unwrap();
            l.microphone = r.device.clone();
            s.rec = Some(r);
            l.last_error = None;
            l.phase = Phase::Recording { since: Instant::now(), locked, mode };
            l.app = s.target.app.clone();
            l.muted = false;
            l.preview.clear();
            l.warn = None;
            l.event(serde_json::json!({"event": "recording_started", "mode": format!("{mode:?}").to_lowercase(), "app": s.target.app}));
        }
        Err(e) => {
            let mut l = live.lock().unwrap();
            l.phase = Phase::Failed { at: Instant::now(), msg: "Can't open microphone".into(), action: BarAction::None };
            l.last_error = Some(microphone_help(&e));
            if settings.tones_on {
                audio::tone(audio::Tone::Error);
            }
            return;
        }
    }
    hotkey::set_session(true, locked);
    if settings.tones_on {
        audio::tone(audio::Tone::Start);
    }
    s.duck = crate::sysaudio::duck(&settings.duck);
    crate::system::debug(&format!("recording started ({mode:?}) in {}", s.target.app));
    // Start the AI app now, while the person talks, so its start-up time is hidden.
    s.prepared = None;
    let rule = prompt::rule_for(&settings.app_rules, &s.target.exe, &s.target.title).cloned().unwrap_or_default();
    let level = if rule.level.is_empty() { settings.level.clone() } else { rule.level.clone() };
    let cleanup_on = settings.cleanup.preset != "off" && level != "verbatim" && (settings.cleanup_when == "always" || mode == Hold::Cleanup);
    if cleanup_on || matches!(mode, Hold::Command | Hold::Ask) {
        // Local AI: start Ollama if needed and load the model into memory meanwhile.
        crate::local_ai::prewarm(&settings.cleanup);
    }
    let dictating = matches!(mode, Hold::Dictate | Hold::Cleanup | Hold::Scratch);
    if cleanup_on && dictating {
        // The same instructions the cleanup will use, so what is prepared now is reused then.
        let mut dict_all = dict.clone();
        if settings.dev_vocab {
            dict_all.extend(cleanup::DEV_VOCAB.iter().map(|s| s.to_string()));
        }
        let st = style_for(&settings, &s.target, &rule, &dict_all, &snippets);
        let sys = prompt::system_with(&st.as_style(&dict_all, &snippets));
        if Prepared::supported(&settings.cleanup.preset) && !settings.lockdown {
            s.prepared = Prepared::start(&settings.cleanup, &sys, &settings.speed).ok();
        } else {
            // Online: open the connection now. On this PC: have the AI read the instructions now.
            providers::warm(&settings.cleanup, &sys, false);
        }
    } else if matches!(mode, Hold::Command | Hold::Ask) {
        providers::warm(&settings.cleanup, "", false);
    }
    // Speech: keep Whisper loaded on this PC, or open the connection to the online service.
    if settings.speech.preset == "local_whisper" {
        if settings.keep_whisper_loaded {
            crate::local_whisper::ensure_server(&whisper_opts(&settings));
        }
    } else {
        providers::warm(&settings.speech, "", true);
    }
}

/// How Whisper on this PC runs for dictation (the server started early must match).
pub fn whisper_opts(st: &Settings) -> crate::local_whisper::Opts {
    crate::local_whisper::Opts {
        language: st.language.clone(),
        model: st.speech.model.clone(),
        fast: st.speed == "fast",
        translate: st.translate_english,
        prompt: String::new(),
        threads: st.whisper_threads,
        gpu: st.whisper_gpu,
    }
}

/// The style for one target app: level and tone (app rule first), own instructions, context.
struct StyleFor {
    level: String,
    tone: String,
    app: String,
    title: String,
    custom: String,
    notes: String,
    samples: String,
    output_language: String,
    compact: bool,
}

impl StyleFor {
    fn as_style<'a>(&'a self, dict: &'a [String], snippets: &'a [crate::store::Snippet]) -> prompt::Style<'a> {
        prompt::Style {
            level: &self.level,
            tone: &self.tone,
            dictionary: dict,
            snippets,
            app: &self.app,
            title: &self.title,
            custom: &self.custom,
            speech_notes: &self.notes,
            samples: &self.samples,
            output_language: &self.output_language,
            compact: self.compact,
        }
    }
}

fn style_for(st: &Settings, t: &Target, rule: &crate::store::AppRule, _dict: &[String], _snippets: &[crate::store::Snippet]) -> StyleFor {
    let tone = if rule.tone.is_empty() { st.tones.get(t.category).cloned().unwrap_or_else(|| crate::store::DEFAULT_TONE.into()) } else { rule.tone.clone() };
    StyleFor {
        level: if rule.level.is_empty() { st.level.clone() } else { rule.level.clone() },
        tone,
        app: t.app.clone(),
        title: if st.use_context { t.title.clone() } else { String::new() },
        custom: st.custom_styles.get(t.category).cloned().unwrap_or_default(),
        notes: st.speech_notes.clone(),
        samples: st.writing_samples.clone(),
        output_language: st.output_language.clone(),
        compact: st.speed == "fast",
    }
}

fn end_session(store: &Arc<Mutex<Store>>, s: &mut Session) {
    hotkey::set_session(false, false);
    crate::sysaudio::restore(s.duck.take());
    if store.lock().unwrap().settings.tones_on {
        audio::tone(audio::Tone::Stop);
    }
}

/// A short tap that wasn't a dictation: drop it without a trace.
fn discard(live: &Arc<Mutex<Live>>, s: &mut Session) {
    s.rec.take();
    s.prepared.take();
    hotkey::set_session(false, false);
    crate::sysaudio::restore(s.duck.take());
    let mut l = live.lock().unwrap();
    l.phase = Phase::Idle;
    l.muted = false;
    l.preview.clear();
}

/// Esc: the recording is set aside for a few seconds (Undo on the bar), and kept in History as a
/// dismissed recording when recordings are saved.
fn cancel(store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, s: &mut Session) {
    let Some(r) = s.rec.take() else { return };
    s.prepared.take(); // stops the AI app that was started early
    end_session(store, s);
    let (samples, rate) = r.stop();
    let secs = samples.len() as f32 / rate.max(1) as f32;
    let mut entry_ts = None;
    let (keep, save) = {
        let st = store.lock().unwrap();
        (st.settings.keep_audio, st.settings.save_history)
    };
    if secs >= 1.0 && keep && save {
        let ts = now();
        let name = save_audio(&samples, rate, ts);
        if !name.is_empty() {
            let mut st = store.lock().unwrap();
            st.history.insert(0, Entry { ts, app: s.target.app.clone(), secs, audio: name, mode: "dictate".into(), dismissed: true, ..Default::default() });
            st.save();
            entry_ts = Some(ts);
        }
    }
    s.cancelled = Some(Cancelled { samples, rate, target: s.target.clone(), mode: s.mode, at: Instant::now(), entry_ts });
    let mut l = live.lock().unwrap();
    l.phase = Phase::Done { at: Instant::now(), msg: "Cancelled".into(), action: BarAction::UndoCancel };
    l.muted = false;
    l.preview.clear();
    l.warn = None;
    l.event(serde_json::json!({"event": "recording_cancelled"}));
}

fn save_audio(samples: &[f32], rate: u32, ts: i64) -> String {
    let pcm = audio::resample_16k(samples, rate);
    let dir = crate::store::audio_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let name = format!("{ts}-{}.wav", std::process::id() % 1000);
    match std::fs::write(dir.join(&name), audio::wav_bytes(&pcm)) {
        Ok(()) => name,
        Err(_) => String::new(),
    }
}

fn on_bar_action(a: BarAction, store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, s: &mut Session, tx: &Sender<Cmd>, wake: &Arc<dyn Fn() + Send + Sync>) {
    match a {
        BarAction::UndoCancel => {
            let Some(c) = s.cancelled.take() else { return };
            if c.at.elapsed() > Duration::from_secs(UNDO_CANCEL_SECS + 2) {
                return;
            }
            if let Some(ts) = c.entry_ts {
                store.lock().unwrap().history.retain(|e| e.ts != ts);
            }
            s.target = c.target.clone();
            s.mode = c.mode;
            process_async(store, live, c.samples, c.rate, c.mode, c.target, None, None, None, tx, wake);
        }
        BarAction::UseOriginal => use_original(store, live),
        BarAction::Retry(ts) => retry_entry(ts, store, live, tx, wake),
        BarAction::Open => live.lock().unwrap().raise = true,
        BarAction::None => {}
    }
}

/// Swap the text QuietFlow just typed for what was said (or what was selected before a rewrite).
fn use_original(store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>) {
    let last = live.lock().unwrap().last.clone();
    if last.before.is_empty() || last.at.map(|t| t.elapsed() > Duration::from_secs(120)).unwrap_or(true) {
        return;
    }
    let st = settings_of(store);
    if !focus_target(last.hwnd) || !winapi::press_undo() {
        live.lock().unwrap().last_error = Some("Couldn't undo in the original window. Your dictation is unchanged.".into());
        return;
    }
    std::thread::sleep(Duration::from_millis(120));
    let r = paste(last.hwnd, &last.exe, &last.before, &paste_opts(&st));
    let mut l = live.lock().unwrap();
    l.phase = match r {
        Ok(()) => Phase::Done { at: Instant::now(), msg: "Swapped for what you said".into(), action: BarAction::None },
        Err(e) => {
            let phase = paste_failure(&e);
            l.last_error = Some(e);
            phase
        }
    };
    l.last.at = None;
}

fn retry_entry(ts: i64, store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, tx: &Sender<Cmd>, wake: &Arc<dyn Fn() + Send + Sync>) {
    let entry = store.lock().unwrap().history.iter().find(|e| e.ts == ts).cloned();
    let Some(e) = entry else { return };
    if e.audio.is_empty() {
        live.lock().unwrap().toast(ToastKind::Bad, "That recording wasn't kept, so it can't be transcribed again.");
        return;
    }
    match audio::read_wav(&crate::store::audio_dir().join(&e.audio)) {
        Ok((samples, rate)) => {
            let target = Target::foreground();
            process_async(store, live, samples, rate, Hold::Dictate, target, Some(e.audio.clone()), Some(ts), None, tx, wake);
        }
        Err(err) => live.lock().unwrap().toast(ToastKind::Bad, format!("Couldn't read the recording: {err}")),
    }
}

fn finish(store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, s: &mut Session, tx: &Sender<Cmd>, wake: &Arc<dyn Fn() + Send + Sync>) {
    let Some(r) = s.rec.take() else { return };
    let prepared = s.prepared.take();
    s.pending_tap = None;
    end_session(store, s);
    let stream_error = r.stream_error();
    let (samples, rate) = r.stop();
    let secs = samples.len() as f32 / rate.max(1) as f32;
    let min_ms = store.lock().unwrap().settings.min_ms.max(100);
    {
        let mut l = live.lock().unwrap();
        l.muted = false;
        l.warn = None;
        l.preview.clear();
    }
    if secs * 1000.0 < min_ms as f32 {
        let mut l = live.lock().unwrap();
        let msg = if samples.is_empty() || stream_error.is_some() {
            l.last_error = Some(microphone_help(stream_error.as_deref().unwrap_or("The microphone returned no audio")));
            "No microphone audio".into()
        } else {
            format!("Hold longer (at least {min_ms} ms)")
        };
        l.phase = Phase::Failed { at: Instant::now(), msg, action: BarAction::None };
        return;
    }
    let target = s.target.clone();
    process_async(store, live, samples, rate, s.mode, target, None, None, prepared, tx, wake);
}

#[allow(clippy::too_many_arguments)]
fn process_async(
    store: &Arc<Mutex<Store>>,
    live: &Arc<Mutex<Live>>,
    samples: Vec<f32>,
    rate: u32,
    mode: Hold,
    target: Target,
    audio_name: Option<String>,
    retry_of: Option<i64>,
    prepared: Option<Prepared>,
    tx: &Sender<Cmd>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) {
    {
        let mut l = live.lock().unwrap();
        l.phase = Phase::Processing { since: Instant::now(), mode };
        l.stage = "Transcribing…".into();
    }
    let (store, live, tx, wake) = (store.clone(), live.clone(), tx.clone(), wake.clone());
    std::thread::spawn(move || {
        let job = Job { samples, rate, mode, target, audio_name, retry_of, before: String::new(), prepared };
        let o = run_job(job, &store, &live, &wake);
        let _ = tx.send(Cmd::Finished(Box::new(o)));
        wake();
    });
}

struct Job {
    samples: Vec<f32>,
    rate: u32,
    mode: Hold,
    target: Target,
    audio_name: Option<String>,
    retry_of: Option<i64>,
    before: String,
    prepared: Option<Prepared>,
}

/// How long to wait for the AI's cleanup before pasting QuietFlow's own tidy-up: the person's
/// limit, or a few seconds in "Fastest", otherwise as long as it takes.
fn ai_wait_limit(st: &Settings) -> Option<std::time::Duration> {
    if st.ai_wait_secs > 0.0 {
        return Some(std::time::Duration::from_secs_f32(st.ai_wait_secs.max(0.5)));
    }
    (st.speed == "fast").then(|| std::time::Duration::from_secs_f32(crate::store::FAST_AI_WAIT_SECS))
}

fn stage(live: &Arc<Mutex<Live>>, wake: &Arc<dyn Fn() + Send + Sync>, m: &str) {
    live.lock().unwrap().stage = m.to_string();
    wake();
}

/// Recognise speech, with the local fallback when a cloud service fails.
pub fn recognise(settings: &Settings, dict: &[String], pcm: &[f32]) -> Result<(String, Option<String>), String> {
    // The speaker's own words, as a short hint: a long list makes Whisper skip speech. (The
    // developer vocabulary and longer dictionaries are applied to the text afterwards instead.)
    let mut hint = String::new();
    for w in dict.iter().map(|w| w.trim()).filter(|w| !w.is_empty()).take(30) {
        if hint.len() + w.len() + 2 > 200 {
            break;
        }
        if !hint.is_empty() {
            hint.push_str(", ");
        }
        hint.push_str(w);
    }
    let opts = providers::SpeechOpts {
        language: settings.language.clone(),
        hint,
        speed: settings.speed.clone(),
        translate: settings.translate_english,
        threads: settings.whisper_threads,
        gpu: settings.whisper_gpu,
    };
    let run = |cfg: &crate::store::ServiceCfg| -> Result<String, String> {
        let mut raw = String::new();
        for part in pcm.chunks(audio::RATE as usize * CHUNK_SECS) {
            let t = providers::transcribe_with(cfg, &opts, &audio::wav_bytes(part))?;
            if !raw.is_empty() && !t.is_empty() {
                raw.push(' ');
            }
            raw.push_str(t.trim());
        }
        Ok(raw.trim().to_string())
    };
    match run(&settings.speech) {
        Ok(t) => Ok((t, None)),
        Err(e) => {
            let cloud = settings.speech.preset != "local_whisper";
            let default_model = crate::local_whisper::MODEL_FILE;
            if cloud && settings.local_fallback && crate::local_whisper::installed_with(default_model) {
                let local = crate::store::ServiceCfg { preset: "local_whisper".into(), base_url: String::new(), model: default_model.into(), api_key: String::new() };
                let t = run(&local)?;
                Ok((t, Some(format!("{e} Whisper on this PC was used instead."))))
            } else {
                Err(e)
            }
        }
    }
}

fn microphone_help(reason: &str) -> String {
    let windows = if cfg!(windows) {
        " In Windows Settings → Privacy & security → Microphone, allow desktop apps to access the microphone."
    } else {
        ""
    };
    format!("{reason}. Check the mute switch and Settings → General → Microphone.{windows}")
}

/// Apply the selected gain and trim before checking the level. Otherwise a
/// quiet word or a short answer surrounded by silence can be discarded.
fn prepare_audio(mut pcm: Vec<f32>, settings: &Settings) -> Option<Vec<f32>> {
    if settings.boost_quiet {
        audio::boost(&mut pcm);
    }
    if settings.trim_silence {
        pcm = audio::trim_silence(&pcm);
    }
    (audio::rms(&pcm) >= SILENCE_RMS).then_some(pcm)
}

fn run_job(job: Job, store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, wake: &Arc<dyn Fn() + Send + Sync>) -> Outcome {
    let t0 = Instant::now();
    let (settings, dict, snippets, replacements, filters, transforms) = {
        let st = store.lock().unwrap();
        (st.settings.clone(), st.dictionary.clone(), st.snippets.clone(), st.replacements.clone(), st.filters.clone(), st.transforms.clone())
    };
    let mut o = Outcome {
        raw: String::new(),
        text: String::new(),
        before: job.before.clone(),
        secs: 0.0,
        ms: 0,
        speech_ms: 0,
        polish_ms: 0,
        warning: None,
        audio: job.audio_name.clone().unwrap_or_default(),
        press_enter: false,
        mode: job.mode,
        kind: Kind::Done("Didn't catch that".into()),
        retry_of: job.retry_of,
        label: "cleanup".into(),
        target: job.target.clone(),
    };
    let pcm = audio::resample_16k(&job.samples, job.rate);
    o.secs = pcm.len() as f32 / audio::RATE as f32;
    let Some(pcm) = prepare_audio(pcm, &settings) else {
        o.kind = Kind::Failed(microphone_help("No sound detected"));
        return o;
    };
    // Only copy a selection once we have audio to work with.
    let selection = if matches!(job.mode, Hold::Command | Hold::Ask) { winapi::copy_selection() } else { None };
    if o.audio.is_empty() && settings.keep_audio && settings.save_history {
        o.audio = save_audio(&pcm, audio::RATE, now());
    }
    let t_speech = Instant::now();
    let recognised = recognise(&settings, &dict, &pcm);
    o.speech_ms = t_speech.elapsed().as_millis() as u64;
    let raw = match recognised {
        Ok((t, warn)) => {
            o.warning = warn;
            t
        }
        Err(e) => {
            o.kind = Kind::Failed(e);
            o.ms = t0.elapsed().as_millis() as u64;
            return o;
        }
    };
    o.raw = raw.clone();
    if raw.trim().is_empty() {
        o.kind = Kind::Failed("No words recognized. Check the microphone level and the speech language in Settings → General.".into());
        return o;
    }
    let t = &job.target;
    let code_app = prompt::is_code_app(&t.exe, &t.title);
    let mut dict_all = dict.clone();
    if settings.dev_vocab {
        dict_all.extend(cleanup::DEV_VOCAB.iter().map(|s| s.to_string()));
    }
    let copts = cleanup::Opts {
        replacements: &replacements,
        filters: &filters,
        dictionary: &dict_all,
        sound_match: settings.sound_match,
        code_syntax: settings.code_syntax,
        symbols: settings.spoken_symbols,
        inline: settings.inline_commands,
        code_app: code_app && settings.code_names,
        file_tags: settings.file_mentions && prompt::is_tagging_editor(&t.exe),
        wake: settings.wake_phrase && job.mode != Hold::Ask,
        assistant_name: &settings.assistant_name,
        corrections: {
            let rule_level = prompt::rule_for(&settings.app_rules, &t.exe, &t.title).map(|r| r.level.clone()).unwrap_or_default();
            let level = if rule_level.is_empty() { settings.level.clone() } else { rule_level };
            level != "tidy" && level != "verbatim"
        },
    };
    match job.mode {
        Hold::Ask => {
            stage(live, wake, "Thinking…");
            let question = cleanup::prepass(&raw, &cleanup::Opts::default()).text;
            match crate::assistant::answer(&question, selection.as_deref(), store, &settings) {
                Ok(reply) => {
                    o.text = reply.text.clone();
                    o.kind = Kind::Answer { question, answer: reply.text, selection, confirm: reply.confirm };
                }
                Err(e) => o.kind = Kind::Failed(e),
            }
        }
        Hold::Command => {
            stage(live, wake, "Working…");
            let instruction = cleanup::prepass(&raw, &cleanup::Opts::default()).text;
            let intent = if selection.is_none() { crate::assistant::system_intent(&instruction) } else { None };
            if let Some(done) = intent {
                o.kind = Kind::Done(done);
            } else {
                let result = match &selection {
                    Some(sel) => providers::chat(&settings.cleanup, &prompt::command_edit(), &prompt::command_user(&instruction, sel), "quality"),
                    None => providers::chat(&settings.cleanup, &prompt::generate(&t.app), &instruction, "quality"),
                };
                match result {
                    Ok(text) => {
                        o.text = cleanup::finish(&prompt::tidy(&text), &copts);
                        o.before = selection.unwrap_or_default();
                        o.kind = Kind::Type;
                        o.label = "command".into();
                    }
                    Err(e) => o.kind = Kind::Failed(format!("Voice edit needs an AI: {e}")),
                }
            }
        }
        Hold::Dictate | Hold::Cleanup | Hold::Scratch => {
            let prep = cleanup::prepass(&raw, &copts);
            o.press_enter = prep.press_enter;
            if let Some(desc) = prep.write_for_me {
                stage(live, wake, "Writing…");
                match providers::chat(&settings.cleanup, &prompt::generate(&t.app), &desc, "quality") {
                    Ok(text) => {
                        o.text = cleanup::finish(&prompt::tidy(&text), &copts);
                        o.kind = if job.mode == Hold::Scratch { Kind::Note } else { Kind::Type };
                        o.label = "command".into();
                    }
                    Err(e) => o.kind = Kind::Failed(format!("Writing from a description needs an AI: {e}")),
                }
            } else {
                let rule = prompt::rule_for(&settings.app_rules, &t.exe, &t.title).cloned().unwrap_or_default();
                let sf = style_for(&settings, t, &rule, &dict_all, &snippets);
                let ai_on = settings.cleanup.preset != "off"
                    && sf.level != "verbatim"
                    && (settings.cleanup_when == "always" || job.mode == Hold::Cleanup);
                let tiny = settings.speed == "fast" && word_count(&prep.text) <= FAST_SKIP_WORDS;
                // Nothing for the AI to do: QuietFlow's own pass already left the text as the AI
                // would write it, so asking would only add waiting.
                let clean = settings.skip_clean
                    && prompt::already_clean(&prep.text, &sf.level, &sf.tone)
                    && sf.custom.trim().is_empty()
                    && sf.notes.trim().is_empty()
                    && sf.samples.trim().is_empty()
                    && sf.output_language.trim().is_empty();
                let mut text;
                if ai_on && !tiny && !clean && !prep.text.trim().is_empty() {
                    stage(live, wake, "Tidying…");
                    let t_polish = Instant::now();
                    // The AI answers on its own thread, so a time limit can be kept.
                    let user = prompt::user(&prep.text);
                    let system = prompt::system_with(&sf.as_style(&dict_all, &snippets));
                    let (cfg, speed, prepared) = (settings.cleanup.clone(), settings.speed.clone(), job.prepared);
                    let (live2, wake2) = (live.clone(), wake.clone());
                    let (atx, arx) = std::sync::mpsc::channel::<Result<String, String>>();
                    std::thread::spawn(move || {
                        let fresh = || providers::chat(&cfg, &system, &user, &speed);
                        let answer = match prepared {
                            // If the app started early fails for any reason, try once more from scratch.
                            Some(p) => p.finish(&user).or_else(|_| {
                                stage(&live2, &wake2, "Retrying…");
                                fresh()
                            }),
                            None => fresh(),
                        };
                        let _ = atx.send(answer);
                    });
                    let limit = ai_wait_limit(&settings);
                    let answer: Result<String, String> = match limit {
                        Some(d) => match arx.recv_timeout(d) {
                            Ok(r) => r,
                            Err(_) => Err(format!(
                                "The AI took longer than {:.0} s, so QuietFlow's own tidy-up was used. Change the limit in Settings → AI cleanup.",
                                d.as_secs_f32()
                            )),
                        },
                        None => arx.recv().unwrap_or_else(|_| Err("The AI stopped unexpectedly.".into())),
                    };
                    o.polish_ms = t_polish.elapsed().as_millis() as u64;
                    let mut allowed: Vec<String> = dict_all.clone();
                    allowed.extend(snippets.iter().map(|s| s.text.clone()));
                    allowed.extend(replacements.iter().map(|r| r.to.clone()));
                    match answer {
                        Ok(a) => {
                            let a = prompt::tidy(&a);
                            let broken = prompt::looks_broken(&prep.text, &a);
                            // Output in another language legitimately adds words.
                            let guard = if settings.output_language.trim().is_empty() {
                                cleanup::guard(&prep.text, &a, &sf.level, &allowed)
                            } else {
                                Ok(())
                            };
                            match (broken, guard) {
                                (false, Ok(())) => {
                                    if !a.trim().is_empty() {
                                        text = a;
                                    } else {
                                        text = prompt::local_format(&prep.text);
                                    }
                                }
                                (_, Err(why)) => {
                                    text = prompt::local_format(&prep.text);
                                    o.warning = Some(format!("The AI's answer was set aside ({why}), so your own words were used."));
                                }
                                _ => {
                                    text = prompt::local_format(&prep.text);
                                    o.warning = Some("The AI's answer didn't look like your words, so the plain transcript was used. A larger model may work better.".into());
                                }
                            }
                        }
                        Err(e) if e.starts_with("The AI took longer") => {
                            text = prompt::local_format(&prep.text);
                            o.warning = Some(e);
                        }
                        Err(e) => {
                            text = prompt::local_format(&prep.text);
                            o.warning = Some(format!("AI cleanup failed, used the plain transcript. {e}"));
                        }
                    }
                } else {
                    drop(job.prepared);
                    text = if tiny && ai_on { prompt::quick_tidy(&prep.text, &sf.tone) } else { prompt::local_format(&prep.text) };
                }
                text = prompt::apply_snippets(&cleanup::finish(&text, &copts), &snippets);
                // A rewrite after every dictation (the Rewrites page, or an app rule).
                let tname = if !rule.transform.is_empty() { rule.transform.clone() } else { settings.auto_transform.clone() };
                if let Some(tr) = transforms.iter().find(|x| !tname.is_empty() && x.name == tname) {
                    stage(live, wake, &format!("{}…", tr.name));
                    if let Ok(out) = providers::chat(&settings.cleanup, &prompt::transform(&tr.prompt), &prompt::text_user(&text), &settings.speed) {
                        let out = prompt::tidy(&out);
                        if !out.is_empty() && !prompt::looks_broken(&text, &out) {
                            o.before = text.clone();
                            text = out;
                            o.label = "transform".into();
                        }
                    }
                }
                o.press_enter |= rule.enter || settings.auto_enter;
                o.text = text;
                o.kind = if job.mode == Hold::Scratch { Kind::Note } else { Kind::Type };
            }
        }
    }
    o.ms = t0.elapsed().as_millis() as u64;
    o
}

/// A saved rewrite applied to the selected text (its own shortcut).
fn run_transform(i: usize, store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, tx: &Sender<Cmd>, wake: &Arc<dyn Fn() + Send + Sync>) {
    let (tr, settings) = {
        let st = store.lock().unwrap();
        (st.transforms.get(i).cloned(), st.settings.clone())
    };
    let Some(tr) = tr else { return };
    let target = Target::foreground();
    {
        let mut l = live.lock().unwrap();
        l.phase = Phase::Processing { since: Instant::now(), mode: Hold::Command };
        l.stage = format!("{}…", tr.name);
    }
    let (live, tx, wake) = (live.clone(), tx.clone(), wake.clone());
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let mut o = Outcome {
            raw: String::new(),
            text: String::new(),
            before: String::new(),
            secs: 0.0,
            ms: 0,
            speech_ms: 0,
            polish_ms: 0,
            warning: None,
            audio: String::new(),
            press_enter: false,
            mode: Hold::Command,
            kind: Kind::Done("Select some text first".into()),
            retry_of: None,
            label: "transform".into(),
            target: target.clone(),
        };
        if let Some(sel) = winapi::copy_selection() {
            match providers::chat(&settings.cleanup, &prompt::transform(&tr.prompt), &prompt::text_user(&sel), &settings.speed) {
                Ok(out) => {
                    o.raw = sel.clone();
                    o.before = sel;
                    o.text = prompt::tidy(&out);
                    o.kind = Kind::Type;
                }
                Err(e) => o.kind = Kind::Failed(format!("{} needs an AI: {e}", tr.name)),
            }
        }
        o.ms = t0.elapsed().as_millis() as u64;
        live.lock().unwrap().stage.clear();
        let _ = tx.send(Cmd::Finished(Box::new(o)));
        wake();
    });
}

fn deliver(store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, _s: &mut Session, o: Outcome, _tx: &Sender<Cmd>, _wake: &Arc<dyn Fn() + Send + Sync>) {
    let st = settings_of(store);
    // The app the recording started in (rewrites: the one the selection was in).
    let target = o.target.clone();
    let mode_name = match o.mode {
        Hold::Command => if o.label == "transform" { "transform" } else { "command" },
        Hold::Ask => "ask",
        Hold::Scratch => "scratch",
        _ => "dictate",
    };
    match o.kind.clone() {
        Kind::Done(msg) => {
            let mut l = live.lock().unwrap();
            l.phase = Phase::Done { at: Instant::now(), msg, action: BarAction::None };
        }
        Kind::Failed(e) => {
            // Keep the recording so it can be retried.
            let mut action = BarAction::None;
            if !o.audio.is_empty() && st.save_history {
                let ts = o.retry_of.unwrap_or_else(now);
                let mut sto = store.lock().unwrap();
                if !sto.history.iter().any(|x| x.ts == ts) {
                    sto.history.insert(0, Entry { ts, app: target.app.clone(), secs: o.secs, audio: o.audio.clone(), mode: mode_name.into(), failed: true, ..Default::default() });
                    sto.save();
                }
                action = BarAction::Retry(ts);
            }
            crate::system::log(&format!("dictation failed: {e}"));
            if st.tones_on {
                audio::tone(audio::Tone::Error);
            }
            let mut l = live.lock().unwrap();
            l.phase = Phase::Failed { at: Instant::now(), msg: short(&e), action };
            l.last_error = Some(e);
        }
        Kind::Answer { question, answer, selection, confirm } => {
            record(store, &st, &o, &target, mode_name);
            if st.speak_answers {
                crate::assistant::speak(&answer);
            }
            let mut l = live.lock().unwrap();
            l.answer = Some(Answer { question, text: answer, selection, hwnd: target.hwnd, exe: target.exe.clone(), confirm, at: Instant::now() });
            l.phase = Phase::Done { at: Instant::now(), msg: "Answered".into(), action: BarAction::None };
            l.event(serde_json::json!({"event": "answer"}));
        }
        Kind::Note => {
            record(store, &st, &o, &target, mode_name);
            {
                let mut sto = store.lock().unwrap();
                let ts = now();
                let title: String = o.text.lines().next().unwrap_or("").chars().take(48).collect();
                sto.notes.insert(0, Note { id: ts, title, text: o.text.clone(), ts, pinned: false });
                sto.save();
            }
            let mut l = live.lock().unwrap();
            l.phase = Phase::Done { at: Instant::now(), msg: "Saved to Notepad".into(), action: BarAction::None };
        }
        Kind::Type => {
            if o.text.trim().is_empty() {
                live.lock().unwrap().phase = Phase::Done { at: Instant::now(), msg: "Didn't catch that".into(), action: BarAction::None };
                return;
            }
            record(store, &st, &o, &target, mode_name);
            let rule = prompt::rule_for(&st.app_rules, &target.exe, &target.title).cloned().unwrap_or_default();
            // Send it elsewhere instead of typing (app rule).
            if !rule.deliver.is_empty() {
                let msg = route(&rule.deliver, &st, &o, &target);
                live.lock().unwrap().phase = Phase::Done { at: Instant::now(), msg, action: BarAction::None };
                fire_hooks(&st, &o, &target);
                return;
            }
            let mut method = if rule.output.is_empty() { st.output_method.clone() } else { rule.output.clone() };
            if !st.auto_paste {
                method = "copy".into();
            }
            // No text box to type into (the desktop): keep it in the Notepad instead.
            if method != "copy" && winapi::is_desktop(target.hwnd) {
                {
                    let mut sto = store.lock().unwrap();
                    let ts = now();
                    sto.notes.insert(0, Note { id: ts, title: "Dictation".into(), text: o.text.clone(), ts, pinned: false });
                    sto.save();
                }
                let mut l = live.lock().unwrap();
                l.phase = Phase::Done { at: Instant::now(), msg: "No text box: saved to Notepad".into(), action: BarAction::None };
                l.toast_with(ToastKind::Info, "There was no text box to type into, so your words are in the Notepad.", "Open", ToastAction::OpenPage("notepad"));
                return;
            }
            // Smart spacing: a dictation right after another one in the same window starts with a space.
            let mut text = o.text.clone();
            {
                let l = live.lock().unwrap();
                let recent = l.last.at.map(|t| t.elapsed() < Duration::from_secs(120)).unwrap_or(false);
                if st.smart_spacing && recent && l.last.hwnd == target.hwnd && method != "copy" {
                    let prev_end = l.last.after.chars().last();
                    let starts_word = text.chars().next().map(|c| c.is_alphanumeric() || c == '"' || c == '(').unwrap_or(false);
                    if prev_end.map(|c| !c.is_whitespace()).unwrap_or(false) && starts_word {
                        text = format!(" {text}");
                    }
                }
            }
            let result = match method.as_str() {
                "copy" => {
                    if winapi::set_clipboard(&text, crate::richtext::to_html(&text).as_deref()) {
                        Ok("Copied")
                    } else {
                        Err("Couldn't put the text on the clipboard.".to_string())
                    }
                }
                "type" => {
                    let chat = matches!(target.category, 0 | 2);
                    winapi::release_held_modifiers();
                    if focus_target(target.hwnd) && winapi::type_text(&text, chat) {
                        Ok("Typed")
                    } else {
                        paste(target.hwnd, &target.exe, &text, &paste_opts(&st)).map(|_| "Pasted")
                    }
                }
                _ => paste(target.hwnd, &target.exe, &text, &paste_opts(&st)).map(|_| "Pasted"),
            };
            if let Err(e) = &result {
                if st.save_history && !st.encrypt_history {
                    write_recovery(&o.text);
                }
                let mut l = live.lock().unwrap();
                l.phase = paste_failure(e);
                l.last_error = Some(e.clone());
            } else {
                if o.press_enter && method != "copy" && (!cfg!(windows) || winapi::foreground() == target.hwnd) {
                    std::thread::sleep(Duration::from_millis(120));
                    winapi::press_enter(false);
                }
                let words = word_count(&o.text);
                let verb = result.unwrap_or("Pasted");
                let swapped = !o.before.is_empty() || (o.raw.trim() != o.text.trim() && !o.raw.is_empty());
                let mut l = live.lock().unwrap();
                l.last = LastDelivery {
                    hwnd: target.hwnd,
                    exe: target.exe.clone(),
                    at: Some(Instant::now()),
                    before: if o.before.is_empty() { o.raw.clone() } else { o.before.clone() },
                    after: text.clone(),
                    kind: o.label.clone(),
                };
                if let Some(w) = &o.warning {
                    l.phase = Phase::Failed { at: Instant::now(), msg: "Cleanup set aside, pasted as heard".into(), action: BarAction::None };
                    l.last_error = Some(w.clone());
                } else {
                    l.phase = Phase::Done {
                        at: Instant::now(),
                        msg: format!("{verb} {words} words · {:.1}s", o.ms as f32 / 1000.0),
                        action: if swapped && method != "copy" { BarAction::UseOriginal } else { BarAction::None },
                    };
                    l.last_error = None; // a good dictation clears an old warning
                }
                l.event(serde_json::json!({"event": "dictation", "text": o.text, "raw": o.raw, "app": target.app, "words": words, "mode": mode_name}));
            }
            fire_hooks(&st, &o, &target);
        }
    }
}

/// Save the dictation in History (or update the retried entry).
fn record(store: &Arc<Mutex<Store>>, st: &Settings, o: &Outcome, target: &Target, mode: &str) {
    if !st.save_history {
        return;
    }
    let mut sto = store.lock().unwrap();
    let entry = Entry {
        ts: o.retry_of.unwrap_or_else(now),
        raw: o.raw.clone(),
        text: o.text.clone(),
        app: target.app.clone(),
        words: word_count(&o.text),
        secs: o.secs,
        ms: o.ms,
        speech_ms: o.speech_ms,
        polish_ms: o.polish_ms,
        audio: o.audio.clone(),
        mode: mode.into(),
        dismissed: false,
        failed: false,
    };
    if let Some(ts) = o.retry_of {
        if let Some(e) = sto.history.iter_mut().find(|e| e.ts == ts) {
            *e = entry;
        } else {
            sto.history.insert(0, entry);
        }
    } else {
        sto.history.insert(0, entry);
    }
    sto.prune();
    sto.save();
}

/// Where text goes when an app rule sends it elsewhere.
fn route(how: &str, st: &Settings, o: &Outcome, target: &Target) -> String {
    match how {
        "webhook" => {
            post_webhook(st, o, target);
            "Sent to your webhook".into()
        }
        "program" => {
            run_hook(st, o, target);
            "Sent to your program".into()
        }
        "assistant" => {
            // The dictation becomes a question; the answer card opens.
            "Sent to the assistant".into()
        }
        _ => "Done".into(),
    }
}

fn payload(o: &Outcome, target: &Target) -> serde_json::Value {
    serde_json::json!({
        "event": "dictation",
        "text": o.text,
        "raw": o.raw,
        "app": target.app,
        "words": word_count(&o.text),
        "seconds": o.secs,
        "time": chrono::Local::now().to_rfc3339(),
    })
}

fn post_webhook(st: &Settings, o: &Outcome, target: &Target) {
    let url = st.webhook_url.trim().to_string();
    if url.is_empty() {
        return;
    }
    // Lockdown allows only addresses on this computer.
    if st.lockdown && !(url.contains("://127.0.0.1") || url.contains("://localhost")) {
        return;
    }
    let body = payload(o, target);
    std::thread::spawn(move || {
        if let Err(e) = ureq::post(&url).timeout(Duration::from_secs(15)).send_json(body) {
            crate::system::log(&format!("webhook failed: {e}"));
        }
    });
}

fn run_hook(st: &Settings, o: &Outcome, target: &Target) {
    let cmd = st.hook_command.trim().to_string();
    if cmd.is_empty() {
        return;
    }
    let body = payload(o, target).to_string();
    std::thread::spawn(move || {
        let c = if cfg!(windows) {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", &cmd]);
            c
        } else {
            let mut c = std::process::Command::new("sh");
            c.args(["-c", &cmd]);
            c
        };
        if let Err(e) = crate::cli::run(c, &body) {
            crate::system::log(&format!("program after dictation failed: {e}"));
        }
    });
}

/// Webhook and "run a program" after every dictation (Settings → Integrations).
fn fire_hooks(st: &Settings, o: &Outcome, target: &Target) {
    post_webhook(st, o, target);
    run_hook(st, o, target);
}

/// When typing fails, nothing is lost: the text also goes into recovery.txt next to the settings.
fn write_recovery(text: &str) {
    let p = crate::store::data_dir().join("recovery.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        use std::io::Write;
        let _ = writeln!(f, "--- {}\n{text}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(34).collect();
    if s.chars().count() > 34 {
        format!("{t}…")
    } else {
        t
    }
}

/// How the text is pasted.
#[derive(Clone, Copy)]
pub struct PasteOpts {
    pub restore: bool,
    /// Keep pictures and files on the clipboard too (Windows).
    pub rich: bool,
    /// How long to wait before putting the old clipboard back.
    pub restore_ms: u64,
}

/// How long the pasted text stays on the clipboard before the old contents come back.
pub const DEFAULT_RESTORE_MS: u64 = 450;

impl Default for PasteOpts {
    fn default() -> Self {
        PasteOpts { restore: true, rich: true, restore_ms: DEFAULT_RESTORE_MS }
    }
}

/// On Windows, never type into a different window if the original target
/// closed or refused focus. The other platforms can only use the active app.
fn focus_target(hwnd: isize) -> bool {
    if cfg!(windows) && !winapi::focus(hwnd) {
        return false;
    }
    std::thread::sleep(Duration::from_millis(60));
    !cfg!(windows) || winapi::foreground() == hwnd
}

fn paste_failure(error: &str) -> Phase {
    Phase::Failed { at: Instant::now(), msg: short(error), action: BarAction::None }
}

/// Put text on the clipboard, refocus the window that was active when talking started
/// so the text lands where you were, paste, then restore
/// the old clipboard (pictures and files included on Windows).
/// If sending the shortcut fails, leave the dictation available for a manual paste.
pub fn paste(hwnd: isize, exe: &str, text: &str, p: &PasteOpts) -> Result<(), String> {
    let blocked = winapi::paste_blocked_by_uipi(hwnd);
    // When the paste can't go through, the text must stay on the clipboard: no restore.
    let saved = if p.restore && !blocked { Some(winapi::clipboard_save(p.rich)) } else { None };
    // Windows apps expect CRLF line breaks; lists keep their layout. Text with several lines also
    // gets an HTML copy so lists paste as real lists in Word, Gmail, Docs.
    let html = crate::richtext::to_html(text);
    let text = if cfg!(windows) { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.replace("\r\n", "\n") };
    if blocked {
        if !winapi::set_clipboard(&text, html.as_deref()) {
            return Err("Couldn't put the text on the clipboard.".into());
        }
        let app = exe.trim_end_matches(".exe").trim_end_matches(".EXE");
        let app = if app.is_empty() { "The app you're typing in" } else { app };
        return Err(format!(
            "Copied. Press Ctrl+V to paste. Windows blocks typing into {app} because it runs as administrator."
        ));
    }
    // Wait for Ctrl/Shift to be let go so they don't mix with the paste keys;
    // held Alt/Win are let go inside press_paste.
    let t0 = Instant::now();
    while winapi::modifiers_held() && t0.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let Ok(mut cb) = arboard::Clipboard::new() else { return Err("Couldn't open the clipboard.".into()) };
    if !winapi::set_clipboard(&text, html.as_deref()) && cb.set_text(text.clone()).is_err() {
        return Err("Couldn't put the text on the clipboard.".into());
    }
    // Note the clipboard's change counter right after our copy (checked again before restoring).
    let seq_after = winapi::clipboard_seq();
    let focused = focus_target(hwnd);
    if winapi::clipboard_seq() != seq_after {
        return Err("Clipboard changed before paste. Try Paste last again.".into());
    }
    if !focused {
        return Err("Copied. Press Ctrl+V to paste. QuietFlow couldn't return to the original window.".into());
    }
    if !winapi::press_paste(exe) {
        return Err("Copied. Paste manually. The app didn't accept the paste shortcut.".into());
    }
    if let Some(old) = saved {
        std::thread::sleep(Duration::from_millis(p.restore_ms));
        // Preserve anything copied since our paste.
        if winapi::clipboard_seq() == seq_after && !old.is_empty() {
            winapi::clipboard_restore(&old);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_speech_is_boosted_before_silence_detection() {
        let mut settings = Settings::default();
        let quiet: Vec<f32> = (0..audio::RATE).map(|i| (i as f32 * 0.05).sin() * 0.001).collect();
        assert!(audio::rms(&quiet) < SILENCE_RMS);
        assert!(prepare_audio(quiet.clone(), &settings).is_some());
        assert!(prepare_audio(vec![0.0; 16_000], &settings).is_none());
        settings.boost_quiet = false;
        assert!(prepare_audio(quiet, &settings).is_none());
    }

    #[test]
    fn silent_recordings_report_the_microphone_problem() {
        let job = Job {
            samples: vec![0.0; 48_000], rate: 48_000, mode: Hold::Dictate, target: Target::default(),
            audio_name: None, retry_of: None, before: String::new(), prepared: None,
        };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let o = run_job(job, &Arc::new(Mutex::new(Store::default())), &Arc::new(Mutex::new(Live::default())), &wake);
        assert!(matches!(o.kind, Kind::Failed(ref e) if e.contains("No sound") && e.contains("Microphone")));
        assert!(o.audio.is_empty());
    }
}
