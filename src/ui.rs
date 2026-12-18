//! The main window: sidebar (Home, Meetings, Rewrites, Notepad, Stats, Tone, Vocabulary, Saved
//! phrases; Help and Settings below), light/dark/system theme, pop-up notices, the assistant's
//! answer card, the before/after view, the first-start guide and the unlock screen. Meetings,
//! Stats, Rewrites, Notepad and Help are in pages.rs, Settings in settings_ui.rs.

use crate::audio;
use crate::controller::{BarAction, Cmd, Live, Phase, ToastAction, ToastKind};
use crate::hotkey::{self, Capture};
use crate::providers;
use crate::store::{self, Replacement, Snippet, Store, CATEGORIES, LEVELS, TONES};
use crate::theme::*;
use chrono::{Datelike, Local, TimeZone};
use eframe::egui::{self, Color32, Frame, Margin, RichText, Rounding, Stroke, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Page {
    Home,
    Meetings,
    Rewrites,
    Notepad,
    Stats,
    Tone,
    Vocabulary,
    /// "Saved phrases" in the sidebar.
    Phrases,
    Settings,
    Help,
    /// Only the floating-bar preview (used with `--page bar` for screenshots).
    BarPreview,
}

impl Page {
    /// The page for an id: what `--page` takes, the screenshot names, and notices that open a page.
    pub fn from_id(id: &str) -> Page {
        match id {
            "meetings" => Page::Meetings,
            "rewrites" => Page::Rewrites,
            "notepad" => Page::Notepad,
            "stats" => Page::Stats,
            "tone" => Page::Tone,
            "vocabulary" => Page::Vocabulary,
            "phrases" => Page::Phrases,
            "settings" => Page::Settings,
            "help" => Page::Help,
            "bar" => Page::BarPreview,
            _ => Page::Home,
        }
    }
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum SettingsTab {
    General,
    Speech,
    Cleanup,
    /// "Code".
    Coding,
    /// "Integrations".
    Connections,
    System,
    Privacy,
}

/// Pictures of the floating bar in each state.
pub fn bar_preview(ui: &mut egui::Ui, combo: &str) {
    let (dummy, _) = std::sync::mpsc::channel::<Cmd>();
    let now = Instant::now();
    let states: [(&str, Phase, &str, bool); 6] = [
        ("Waiting (small handle)", Phase::Idle, "", false),
        ("Hover: click to dictate", Phase::Idle, "", true),
        ("Listening: cancel · live voice · timer · stop", Phase::Recording { since: now - Duration::from_secs(7), locked: true, mode: hotkey::Hold::Dictate }, "", false),
        ("Voice edit (rewrite the selection)", Phase::Recording { since: now - Duration::from_secs(3), locked: false, mode: hotkey::Hold::Command }, "", false),
        ("Working on it", Phase::Processing { since: now - Duration::from_millis(1200), mode: hotkey::Hold::Dictate }, "Tidying…", false),
        ("Done (with “use what I said”)", Phase::Done { at: now, msg: "Pasted 24 words · 2.9s".into(), action: BarAction::UseOriginal }, "", false),
    ];
    for (label, phase, stage, hovered) in states.iter() {
        ui.label(muted(*label).size(12.5));
        crate::bar::Bar::preview(ui, &crate::bar::BarInput::preview(phase, stage, &dummy, combo), *hovered);
        ui.add_space(4.0);
    }
}

pub type TestSlot = Arc<Mutex<Option<(bool, String)>>>;

/// A different settings slot, endpoint or account needs a different list.
/// Keep credentials out of the UI cache and its debug representation.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModelKey {
    pub(crate) speech: bool,
    account: u64,
}

#[derive(Clone)]
pub enum ModelList {
    Loading(Instant),
    Ready(Arc<providers::catalog::Catalog>),
    Failed(String),
}
pub type ModelCache = Arc<Mutex<HashMap<ModelKey, ModelList>>>;

pub fn model_key(cfg: &store::ServiceCfg, speech: bool) -> ModelKey {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (&cfg.preset, &cfg.base_url, providers::effective_key(cfg), providers::lockdown()).hash(&mut hash);
    ModelKey { speech, account: hash.finish() }
}

fn load_models(cfg: &store::ServiceCfg, key: ModelKey, cache: &ModelCache, ctx: &egui::Context) {
    let started = Instant::now();
    {
        let mut map = cache.lock().unwrap();
        map.retain(|k, _| k.speech != key.speech);
        map.insert(key, ModelList::Loading(started));
    }
    let (cfg, cache, ctx) = (cfg.clone(), cache.clone(), ctx.clone());
    std::thread::spawn(move || {
        // Let the user finish editing a key or endpoint. Never let an older
        // request repopulate a cleared cache or overwrite a newer refresh.
        let current = |map: &HashMap<ModelKey, ModelList>| {
            matches!(map.get(&key), Some(ModelList::Loading(t)) if *t == started)
        };
        std::thread::sleep(Duration::from_millis(350));
        if !current(&cache.lock().unwrap()) {
            return;
        }
        let result = providers::catalog::load(&cfg, key.speech);
        let mut map = cache.lock().unwrap();
        if current(&map) {
            map.insert(key, match result {
                Ok(v) => ModelList::Ready(Arc::new(v)),
                Err(e) => ModelList::Failed(e),
            });
            ctx.request_repaint();
        }
    });
}

fn model_matches(id: &str, label: &str, query: &str) -> bool {
    let haystack = format!("{id} {label}").to_lowercase();
    query.split_whitespace().all(|word| haystack.contains(&word.to_lowercase()))
}

/// Search is separate from the saved model ID. Only an explicit selection or
/// edit changes it, even if the current model isn't present in the new list.
pub fn model_picker(ui: &mut egui::Ui, id: &str, cfg: &mut store::ServiceCfg, speech: bool, cache: &ModelCache, ctx: &egui::Context, hint: &str) -> bool {
    let key = model_key(cfg, speech);
    let state = cache.lock().unwrap().get(&key).cloned();
    if state.is_none() {
        load_models(cfg, key, cache, ctx);
    }
    let loading = matches!(state, Some(ModelList::Loading(_)) | None);
    let fallback;
    let (entries, notice) = match &state {
        Some(ModelList::Ready(list)) => (&list.entries, list.notice.as_deref()),
        Some(ModelList::Failed(e)) => {
            fallback = Vec::new();
            (&fallback, Some(e.as_str()))
        }
        _ => {
            fallback = providers::catalog::built_in(&cfg.preset, speech);
            (&fallback, None)
        }
    };
    let panel = ui.make_persistent_id((id, key));
    let mut query = ctx.data(|d| d.get_temp::<String>(panel));
    let mut changed = false;
    let mut opening = false;
    ui.horizontal_wrapped(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(110.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_width(110.0);
            ui.label(muted("Model"));
        });
        changed |= ui.add(egui::TextEdit::singleline(&mut cfg.model).hint_text(hint).desired_width(225.0)).changed();
        if ui.button(if query.is_some() { "Close list" } else { "Choose…" }).clicked() {
            opening = query.is_none();
            query = opening.then(String::new);
        }
        if loading {
            ui.spinner();
        } else if ui.button("Refresh").on_hover_text("Check the provider for models again").clicked() {
            load_models(cfg, key, cache, ctx);
        }
        if !cfg.model.is_empty() && (crate::cli::is_cli(&cfg.preset) || crate::local_ai::is_local(&cfg.preset))
            && ui.button("Use default").clicked() {
            cfg.model.clear();
            changed = true;
        }
    });
    if let Some(msg) = notice {
        ui.label(muted(msg).size(12.5));
    }
    if let Some(search) = &mut query {
        let mut close = false;
        ui.push_id(panel, |ui| {
            let response = ui.add(egui::TextEdit::singleline(search).hint_text("Search by model name or ID").desired_width(f32::INFINITY));
            if opening {
                response.request_focus();
            }
            close = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let mut scroll = egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]);
            if response.changed() || opening {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            scroll.show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let mut any = false;
                for (model, note) in entries {
                    if !search.is_empty() && !model_matches(model, note, search) {
                        continue;
                    }
                    any = true;
                    let text = if note.is_empty() { model.clone() } else { format!("{model}    {note}") };
                    if ui.selectable_label(cfg.model == *model, &text).on_hover_text(text).clicked() {
                        cfg.model = model.clone();
                        changed = true;
                        close = true;
                    }
                }
                if !any {
                    ui.label(muted(if loading { "Checking for models…" } else { "No matches. You can type an exact ID in Model." }));
                }
            });
            if entries.iter().any(|(_, note)| note.ends_with("· built-in")) {
                let test = if speech { "Test connection" } else { "Test with a sample" };
                ui.label(muted(format!("Built-in choices depend on your plan. Use {test} to check access.")).size(12.5));
            }
        });
        if close {
            query = None;
        }
    }
    ctx.data_mut(|d| match query {
        Some(s) => d.insert_temp(panel, s),
        None => d.remove::<String>(panel),
    });
    changed
}

/// A file picked with the system's dialog is replaced by a typed path here (no dialog library):
/// files can also be dropped onto the window.
#[derive(Clone)]
pub struct FileJob {
    pub path: PathBuf,
    pub status: String,
    pub result: String,
    pub done: bool,
    pub failed: bool,
}

pub struct QuietApp {
    pub(crate) store: Arc<Mutex<Store>>,
    pub(crate) live: Arc<Mutex<Live>>,
    pub(crate) tx: Sender<Cmd>,
    /// Where the shortcut listener sends keys (swapped if the engine is restarted).
    pub(crate) key_target: hotkey::Target<Cmd>,
    pub(crate) bar: crate::bar::Bar,
    pub(crate) models: ModelCache,
    logo: Option<egui::TextureHandle>,
    last_disk_check: Instant,
    pub(crate) connect_status: Arc<Mutex<HashMap<String, (bool, String)>>>,
    pub(crate) page: Page,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) settings_search: String,
    pub(crate) new_word: String,
    pub(crate) new_from: String,
    pub(crate) new_to: String,
    pub(crate) new_filter: String,
    pub(crate) bulk_words: String,
    pub(crate) fix_wrong: String,
    pub(crate) fix_right: String,
    pub(crate) new_cue: String,
    pub(crate) new_snippet: String,
    pub(crate) import_path: String,
    pub(crate) scratch: String,
    pub(crate) search: String,
    pub(crate) history_app: String,
    pub(crate) history_mode: String,
    pub(crate) show_speech_key: bool,
    pub(crate) show_ai_key: bool,
    pub(crate) speech_test: TestSlot,
    pub(crate) ai_test: TestSlot,
    pub(crate) misc: TestSlot,
    /// Local AI apps found running (None while looking).
    pub(crate) local_found: Arc<Mutex<Option<Vec<crate::local_ai::Found>>>>,
    pub(crate) local_scan_started: bool,
    /// Progress of an Ollama model download started from Settings.
    pub(crate) pull_status: TestSlot,
    pub(crate) mics: Vec<String>,
    last_mic_scan: Instant,
    dirty: Option<Instant>,
    screenshot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    /// Recording a shortcut: which slot, and the keys so far.
    pub(crate) capturing: Option<(String, Capture)>,
    pub(crate) capture_msg: Option<(String, bool, String)>,
    // Pages
    pub(crate) note_open: Option<i64>,
    pub(crate) note_search: String,
    pub(crate) transform_open: Option<usize>,
    pub(crate) meeting_brief: String,
    pub(crate) meeting_open: Option<i64>,
    pub(crate) meeting_question: String,
    pub(crate) meeting_answer: TestSlot,
    pub(crate) meeting_search: String,
    pub(crate) meeting_live_notes: String,
    pub(crate) meeting_consent_open: bool,
    pub(crate) meeting_aux: TestSlot,
    pub(crate) meetings_cache: Option<(Instant, Vec<crate::meetings::Meeting>)>,
    pub(crate) files: Arc<Mutex<Vec<FileJob>>>,
    pub(crate) files_format: String,
    pub(crate) files_path: String,
    pub(crate) card_shot: Option<egui::Rect>,
    pub(crate) onboarding_step: usize,
    pub(crate) onboarding_lang: String,
    pub(crate) onboarding_start_count: usize,
    unlock_pw: String,
    unlock_err: Option<String>,
    pub(crate) update: Arc<Mutex<Option<crate::system::Update>>>,
    pub(crate) pair_addr: String,
    pub(crate) pair_code: String,
    pub(crate) new_password: String,
    pub(crate) hf_spec: String,
    pub(crate) model_file_path: String,
    pub(crate) rule_new: String,
    last_theme_check: Instant,
    applied_dark: Option<bool>,
    last_inbox_check: Instant,
    quitting: bool,
    start_minimized: bool,
    pub(crate) answer_collapsed: bool,
    pub(crate) log_view: Option<String>,
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    Frame::none()
        .fill(card_c())
        .stroke(Stroke::new(1.0_f32, border_c()))
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::same(18.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn soft_box<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    Frame::none()
        .fill(soft2())
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

// Short names for the palette (functions; they follow the theme).
pub fn ink_c() -> Color32 {
    ink()
}
pub fn muted_c() -> Color32 {
    crate::theme::muted()
}
pub fn card_c() -> Color32 {
    crate::theme::card()
}
pub fn border_c() -> Color32 {
    border()
}

pub fn dark_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(strong_text()).strong()).fill(strong()).rounding(Rounding::same(10.0)))
}

/// A small right arrow, drawn (the app's font has no "→" character).
pub fn arrow(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 16.0), egui::Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    let (l, r) = (rect.left() + 4.0, rect.right() - 4.0);
    let s = Stroke::new(1.6_f32, muted_c());
    p.line_segment([egui::pos2(l, y), egui::pos2(r, y)], s);
    p.line_segment([egui::pos2(r - 5.0, y - 4.0), egui::pos2(r, y)], s);
    p.line_segment([egui::pos2(r - 5.0, y + 4.0), egui::pos2(r, y)], s);
}

/// A small remove/close button with a drawn cross (the app's font has no "✕" character).
pub fn x_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, Rounding::same(6.0), hover());
    }
    let r = rect.shrink(7.0);
    let s = Stroke::new(1.6_f32, if resp.hovered() { ink() } else { muted_c() });
    ui.painter().line_segment([r.left_top(), r.right_bottom()], s);
    ui.painter().line_segment([r.right_top(), r.left_bottom()], s);
    resp
}

/// A small filled dot, drawn (the app's font has no "●" character).
pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 16.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.5, color);
}

/// The microphone named in demo mode, where this computer's own microphones are not shown.
pub const DEMO_MIC: &str = "Built-in microphone";

/// The microphones to list: the ones plugged in, or one made-up name in demo mode.
pub fn mic_names() -> Vec<String> {
    if store::is_demo() {
        vec![DEMO_MIC.to_string()]
    } else {
        audio::input_devices()
    }
}

/// A path with the home folder shown as "~", so the account name never appears on screen.
pub fn short_path(p: &std::path::Path) -> String {
    match dirs::home_dir().and_then(|h| p.strip_prefix(h).ok().map(|r| r.to_path_buf())) {
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => p.display().to_string(),
    }
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(crate::theme::muted())
}

pub fn heading(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).size(17.0).strong().color(ink()));
}

pub fn title(ui: &mut egui::Ui, t: &str, sub: &str) {
    ui.label(RichText::new(t).size(28.0).strong().color(ink()));
    if !sub.is_empty() {
        ui.label(muted(sub).size(15.0));
    }
    ui.add_space(14.0);
}

pub fn status_line(ui: &mut egui::Ui, slot: &TestSlot) {
    if let Some((ok, msg)) = slot.lock().unwrap().clone() {
        ui.horizontal_wrapped(|ui| {
            let working = msg.ends_with('…');
            if working {
                ui.spinner();
            }
            let color = if working { ink() } else if ok { good() } else { bad() };
            ui.add(egui::Label::new(RichText::new(msg).color(color).size(13.0)).wrap());
        });
    }
}

/// What a kind of history entry is called on screen (the ids are what the data file holds).
fn mode_label(id: &str) -> &str {
    match id {
        "" => "Everything",
        "command" => "voice edit",
        "transform" => "rewrite",
        "scratch" => "note",
        other => other,
    }
}

pub fn day_label(ts: i64) -> String {
    let Some(dt) = Local.timestamp_opt(ts, 0).single() else { return String::new() };
    let today = Local::now().date_naive();
    let d = dt.date_naive();
    if d == today {
        "Today".into()
    } else if Some(d) == today.pred_opt() {
        "Yesterday".into()
    } else {
        dt.format("%A, %B %-d").to_string()
    }
}

pub fn week_words(s: &Store) -> usize {
    let now = Local::now();
    let start = now.date_naive() - chrono::Duration::days(now.weekday().num_days_from_monday() as i64);
    s.history
        .iter()
        .filter(|e| Local.timestamp_opt(e.ts, 0).single().map(|d| d.date_naive() >= start).unwrap_or(false))
        .map(|e| e.words)
        .sum()
}

pub fn run_test(slot: &TestSlot, ctx: &egui::Context, f: impl FnOnce() -> Result<String, String> + Send + 'static) {
    *slot.lock().unwrap() = Some((true, "Working…".into()));
    let slot = slot.clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let r = f();
        *slot.lock().unwrap() = Some(match r {
            Ok(s) => (true, s),
            Err(e) => (false, e),
        });
        ctx.request_repaint();
    });
}

pub fn preset_picker(ui: &mut egui::Ui, id: &str, cfg: &mut store::ServiceCfg, presets: &[(&str, &str, &str, &str)], speech: bool) -> bool {
    let current = presets.iter().find(|p| p.0 == cfg.preset).map(|p| p.1).unwrap_or("Custom");
    let mut changed = false;
    let lockdown = crate::system::policy().lockdown;
    egui::ComboBox::from_id_salt(id).width(360.0).selected_text(current).show_ui(ui, |ui| {
        ui.set_min_width(360.0);
        egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
            let mut last_group = "";
            for p in presets {
                let group = store::preset_group(p.0, speech);
                if group != last_group {
                    if !last_group.is_empty() {
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new(group.to_uppercase()).size(11.0).color(muted_c()).strong());
                    last_group = group;
                }
                let blocked = lockdown && store::is_cloud(p.0, speech);
                let r = ui.add_enabled(!blocked, egui::SelectableLabel::new(cfg.preset == p.0, p.1));
                if r.clicked() && cfg.preset != p.0 {
                    cfg.preset = p.0.into();
                    cfg.base_url = p.2.into();
                    cfg.model = p.3.into();
                    // Each service keeps its own key (in the system's password store).
                    cfg.api_key = Store::key_for(if speech { "speech" } else { "cleanup" }, p.0);
                    changed = true;
                }
            }
        });
    });
    changed
}

pub fn field_row(ui: &mut egui::Ui, label: &str, value: &mut String, password: bool, hint: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(110.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_width(110.0);
            ui.add(egui::Label::new(muted(label)).truncate());
        });
        let r = ui.add(egui::TextEdit::singleline(value).password(password).hint_text(hint).desired_width(ui.available_width().min(420.0)));
        changed = r.changed();
    });
    changed
}

/// A toggle row: label (and note) on the left, switch on the right.
pub fn toggle_row(ui: &mut egui::Ui, label: &str, note: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 70.0).max(200.0));
            ui.label(RichText::new(label).color(ink()));
            if !note.is_empty() {
                ui.add(egui::Label::new(muted(note).size(12.5)).wrap());
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = toggle(ui, value).changed();
        });
    });
    changed
}

/// An on/off switch.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let bg = if *on { strong() } else { if is_dark() { Color32::from_gray(70) } else { Color32::from_rgb(0xD9, 0xD4, 0xCC) } };
    ui.painter().rect_filled(rect, Rounding::same(11.0), bg);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.0, if *on { strong_text() } else { Color32::WHITE });
    resp
}

/// A chip that can be removed.
pub fn chip(ui: &mut egui::Ui, text: &str) -> bool {
    let mut remove = false;
    Frame::none().fill(soft()).rounding(Rounding::same(14.0)).inner_margin(Margin::symmetric(10.0, 4.0)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text).color(ink()));
            if x_button(ui).on_hover_text("Remove").clicked() {
                remove = true;
            }
        });
    });
    remove
}

impl QuietApp {
    pub fn new(store: Arc<Mutex<Store>>, live: Arc<Mutex<Live>>, tx: Sender<Cmd>, key_target: hotkey::Target<Cmd>, screenshot: Option<PathBuf>, start_minimized: bool) -> Self {
        let count = store.lock().unwrap().history.len();
        Self {
            store,
            live,
            tx,
            key_target,
            bar: crate::bar::Bar::default(),
            models: Arc::new(Mutex::new(HashMap::new())),
            logo: None,
            last_disk_check: Instant::now(),
            connect_status: Arc::new(Mutex::new(HashMap::new())),
            page: Page::Home,
            settings_tab: SettingsTab::General,
            settings_search: String::new(),
            new_word: String::new(),
            new_from: String::new(),
            new_to: String::new(),
            new_filter: String::new(),
            bulk_words: String::new(),
            fix_wrong: String::new(),
            fix_right: String::new(),
            new_cue: String::new(),
            new_snippet: String::new(),
            import_path: String::new(),
            scratch: String::new(),
            search: String::new(),
            history_app: String::new(),
            history_mode: String::new(),
            show_speech_key: false,
            show_ai_key: false,
            speech_test: Arc::new(Mutex::new(None)),
            ai_test: Arc::new(Mutex::new(None)),
            misc: Arc::new(Mutex::new(None)),
            local_found: Arc::new(Mutex::new(None)),
            local_scan_started: false,
            pull_status: Arc::new(Mutex::new(None)),
            mics: mic_names(),
            last_mic_scan: Instant::now(),
            dirty: None,
            screenshot,
            frames: 0,
            shot_requested: false,
            capturing: None,
            capture_msg: None,
            note_open: None,
            note_search: String::new(),
            transform_open: None,
            meeting_brief: String::new(),
            meeting_open: None,
            meeting_question: String::new(),
            meeting_answer: Arc::new(Mutex::new(None)),
            meeting_search: String::new(),
            meeting_live_notes: String::new(),
            meeting_consent_open: false,
            meeting_aux: Arc::new(Mutex::new(None)),
            meetings_cache: None,
            files: Arc::new(Mutex::new(Vec::new())),
            files_format: "text".into(),
            files_path: String::new(),
            card_shot: None,
            onboarding_step: 0,
            onboarding_lang: "en".into(),
            onboarding_start_count: count,
            unlock_pw: String::new(),
            unlock_err: None,
            update: Arc::new(Mutex::new(None)),
            pair_addr: String::new(),
            pair_code: String::new(),
            new_password: String::new(),
            hf_spec: String::new(),
            model_file_path: String::new(),
            rule_new: String::new(),
            last_theme_check: Instant::now() - Duration::from_secs(10),
            applied_dark: None,
            last_inbox_check: Instant::now(),
            quitting: false,
            start_minimized,
            answer_collapsed: false,
            log_view: None,
        }
    }

    /// Open on a given page (used with `--page`, e.g. for screenshots).
    pub fn with_page(mut self, name: &str) -> Self {
        self.page = Page::from_id(name);
        self
    }

    pub fn with_settings_tab(mut self, name: &str) -> Self {
        self.settings_tab = match name {
            "speech" => SettingsTab::Speech,
            "cleanup" => SettingsTab::Cleanup,
            "code" => SettingsTab::Coding,
            "integrations" => SettingsTab::Connections,
            "system" => SettingsTab::System,
            "privacy" => SettingsTab::Privacy,
            _ => SettingsTab::General,
        };
        self
    }

    pub(crate) fn mark(&mut self) {
        self.dirty = Some(Instant::now());
    }

    pub(crate) fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub(crate) fn toast(&self, kind: ToastKind, text: impl Into<String>) {
        self.live.lock().unwrap_or_else(|e| e.into_inner()).toast(kind, text);
    }

    pub(crate) fn ptt_label(&self) -> String {
        hotkey::ptt_label(&self.store.lock().unwrap_or_else(|e| e.into_inner()).settings)
    }

    /// Every shortcut by name, for duplicate detection while recording a new one.
    pub(crate) fn all_shortcuts(&self) -> Vec<(String, Vec<i32>)> {
        let st = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &st.settings;
        let mut v: Vec<(String, Vec<i32>)> = vec![
            ("hold to talk".into(), hotkey::ptt_keys(s)),
            ("Voice edit".into(), s.command_keys.clone()),
            ("Ask".into(), s.ask_keys.clone()),
            ("dictate with cleanup".into(), s.cleanup_keys.clone()),
            ("dictate into the Notepad".into(), s.scratch_keys.clone()),
            ("hands-free".into(), s.handsfree_keys.clone()),
            ("paste last".into(), s.paste_last_keys.clone()),
            ("copy last".into(), s.copy_last_keys.clone()),
            ("paste what you said".into(), s.paste_raw_keys.clone()),
            ("before and after".into(), s.before_after_keys.clone()),
            ("pause QuietFlow".into(), s.pause_keys.clone()),
            ("switch language".into(), s.language_keys.clone()),
            ("meeting bookmark".into(), s.bookmark_keys.clone()),
        ];
        for t in &st.transforms {
            v.push((format!("the {} rewrite", t.name), t.keys.clone()));
        }
        v
    }

    /// A shortcut setting: its keys, "Record keys" to press new ones, and "Clear".
    pub(crate) fn shortcut_row(&mut self, ui: &mut egui::Ui, slot: &str, label: &str, keys: &mut Vec<i32>, clearable: bool) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(300.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_width(300.0);
                ui.add(egui::Label::new(RichText::new(label).color(ink())).truncate());
            });
            let recording = self.capturing.as_ref().map(|c| c.0 == slot).unwrap_or(false);
            if recording {
                let held = self.capturing.as_ref().map(|c| c.1.held()).unwrap_or_default();
                Frame::none().fill(info_bg()).rounding(Rounding::same(8.0)).inner_margin(Margin::symmetric(10.0, 4.0)).show(ui, |ui| {
                    ui.label(RichText::new(if held == "not set" { "Press the keys…".to_string() } else { held }).color(accent()).strong());
                });
                if ui.small_button("Cancel").clicked() {
                    self.capturing = None;
                }
                ui.ctx().request_repaint_after(Duration::from_millis(30));
            } else {
                Frame::none().fill(soft()).rounding(Rounding::same(8.0)).inner_margin(Margin::symmetric(10.0, 4.0)).show(ui, |ui| {
                    ui.label(RichText::new(hotkey::chord_name(keys)).color(if keys.is_empty() { muted_c() } else { ink() }).strong());
                });
                if ui.button("Record keys").on_hover_text("Press the new keys, then let go").clicked() {
                    self.capturing = Some((slot.to_string(), Capture::new()));
                    self.capture_msg = None;
                }
                if clearable && !keys.is_empty() && ui.small_button("Clear").clicked() {
                    keys.clear();
                    changed = true;
                }
            }
            if let Some((s, ok, msg)) = &self.capture_msg {
                if s == slot {
                    ui.label(RichText::new(msg).color(if *ok { good() } else { bad() }).size(12.5));
                }
            }
        });
        // Finished recording this slot?
        let done = match &mut self.capturing {
            Some((s, cap)) if s == slot => cap.tick(),
            _ => None,
        };
        if let Some(new) = done {
            self.capturing = None;
            let others: Vec<(String, Vec<i32>)> = self.all_shortcuts().into_iter().filter(|(_, k)| k != keys).collect();
            match hotkey::check_chord(&new, &others) {
                Ok(()) => {
                    *keys = new;
                    changed = true;
                    self.capture_msg = Some((slot.to_string(), true, "✔ Saved. It works right away.".into()));
                }
                Err(e) => self.capture_msg = Some((slot.to_string(), false, e)),
            }
        }
        changed
    }
}

type FoundSlot = Arc<Mutex<Option<Vec<crate::local_ai::Found>>>>;

/// Look for local AI apps in the background.
pub fn start_local_scan(found: &FoundSlot, ctx: &egui::Context) {
    *found.lock().unwrap() = None;
    let (f, c) = (found.clone(), ctx.clone());
    std::thread::spawn(move || {
        let r = crate::local_ai::scan();
        *f.lock().unwrap() = Some(r);
        c.request_repaint();
    });
}

/// When a background setup finishes, look again and refresh model lists (once per finished setup).
pub fn refresh_after_setup(found: &FoundSlot, models: &ModelCache, ctx: &egui::Context) {
    use std::sync::atomic::Ordering;
    let done = crate::local_ai::SETUP_DONE.load(Ordering::Relaxed);
    let id = egui::Id::new("local_ai_setup_seen");
    let seen = ctx.data(|d| d.get_temp::<u32>(id)).unwrap_or(0);
    if done != seen {
        ctx.data_mut(|d| d.insert_temp(id, done));
        models.lock().unwrap().clear();
        start_local_scan(found, ctx);
    }
}

/// The local AI apps found on this PC, each one click away, plus the one-click free setup.
pub fn local_quick_setup(ui: &mut egui::Ui, ctx: &egui::Context, found: &FoundSlot, started: &mut bool, cfg: &mut store::ServiceCfg, store: &Arc<Mutex<Store>>, models: &ModelCache) -> bool {
    if !*started {
        *started = true;
        start_local_scan(found, ctx);
    }
    refresh_after_setup(found, models, ctx);
    let mut changed = false;
    let list = found.lock().unwrap().clone();
    soft_box(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("AI apps on this PC").strong().color(ink()));
            if list.is_none() {
                ui.spinner();
                ui.label(muted("Looking…").size(12.5));
            } else if ui.small_button("↻ Look again").on_hover_text("Check again for running AI apps").clicked() {
                models.lock().unwrap().clear();
                start_local_scan(found, ctx);
            }
        });
        if let Some(list) = &list {
            if list.is_empty() {
                ui.label(muted("None running right now. QuietFlow looks for Ollama, LM Studio, Jan, llama.cpp, LocalAI, GPT4All, KoboldCpp, text-generation-webui, vLLM and Msty.").size(12.5));
            }
            for f in list {
                ui.horizontal_wrapped(|ui| {
                    dot(ui, good());
                    ui.label(RichText::new(&f.name).strong().color(ink()));
                    let desc = match f.models.len() {
                        0 => "running, no models yet".to_string(),
                        1..=3 => f.models.join(", "),
                        n => format!("{} and {} more", f.models[..2].join(", "), n - 2),
                    };
                    ui.label(muted(desc).size(12.5));
                    if cfg.preset == f.preset {
                        ui.label(RichText::new("✔ in use").color(good()).size(12.5));
                    } else if !f.models.is_empty() && dark_button(ui, "Use").clicked() {
                        *cfg = store::ServiceCfg { preset: f.preset.clone(), base_url: f.base_url.clone(), model: crate::local_ai::best_model(&f.models).unwrap_or_default(), api_key: String::new() };
                        changed = true;
                    }
                });
            }
        }
        let status = crate::local_ai::status();
        let busy = matches!(status, Some((true, _)));
        let ollama_ready = list.as_ref().map(|l| l.iter().any(|f| f.preset == "ollama" && !f.models.is_empty())).unwrap_or(true);
        if !ollama_ready && !busy {
            ui.horizontal_wrapped(|ui| {
                let label = if crate::local_ai::ollama_installed() {
                    "Set up free local AI (start Ollama, get a model)"
                } else if !cfg!(target_os = "macos") {
                    "Set up free local AI (installs Ollama)"
                } else {
                    "Get Ollama (free local AI)"
                };
                if dark_button(ui, label).clicked() {
                    let c2 = ctx.clone();
                    crate::local_ai::setup_in_background(store.clone(), move || c2.request_repaint());
                }
                ui.label(muted("About 2 GB, once. Private, free, no account or key.").size(12.5));
            });
        }
        if let Some((working, msg)) = status {
            ui.horizontal_wrapped(|ui| {
                if working {
                    ui.spinner();
                }
                let color = if working { ink() } else if msg.starts_with('✔') { good() } else { bad() };
                ui.add(egui::Label::new(RichText::new(msg).color(color).size(13.0)).wrap());
            });
        }
    });
    changed
}

/// One-click model downloads for Ollama.
pub fn ollama_downloads(ui: &mut egui::Ui, ctx: &egui::Context, cfg: &store::ServiceCfg, slot: &TestSlot, models: &ModelCache, found: &FoundSlot) {
    let have: Vec<String> = match models.lock().unwrap().get(&model_key(cfg, false)) {
        Some(ModelList::Ready(l)) => l.entries.iter().map(|m| m.0.clone()).collect(),
        _ => vec![],
    };
    let busy = matches!(&*slot.lock().unwrap(), Some((true, m)) if m.ends_with('…'));
    egui::CollapsingHeader::new(RichText::new("Download a model for Ollama").color(ink())).id_salt("ollama_downloads").default_open(have.is_empty()).show(ui, |ui| {
        let mut list: Vec<(&str, &str, &str)> = crate::local_ai::OLLAMA_MODELS.to_vec();
        // A small model that is enough for cleanup (Qwen3 0.6B), one click away.
        if !list.iter().any(|m| m.0 == "qwen3:0.6b") {
            list.insert(0, ("qwen3:0.6b", "Qwen3 0.6B · tiny, fast cleanup model", "0.5 GB"));
        }
        for (name, desc, size) in list {
            ui.horizontal_wrapped(|ui| {
                ui.add_sized([300.0, 22.0], egui::Label::new(RichText::new(desc).color(ink())));
                ui.label(muted(size).size(12.5));
                let got = have.iter().any(|h| h == name || h.trim_end_matches(":latest") == name);
                if got {
                    ui.label(RichText::new("✔ downloaded").color(good()).size(12.5));
                } else if !busy && ui.small_button("Download").clicked() {
                    let (s2, m2, f2, c2) = (slot.clone(), models.clone(), found.clone(), ctx.clone());
                    let api = crate::local_ai::ollama_api(&cfg.base_url);
                    let model = name.to_string();
                    *slot.lock().unwrap() = Some((true, format!("Getting {model} ready…")));
                    std::thread::spawn(move || {
                        let s3 = s2.clone();
                        let c3 = c2.clone();
                        let r = crate::local_ai::pull(&api, &model, &move |m| {
                            *s3.lock().unwrap() = Some((true, if m.ends_with('…') { m } else { format!("{m}…") }));
                            c3.request_repaint();
                        });
                        *s2.lock().unwrap() = Some(match r {
                            Ok(()) => (true, format!("✔ {model} is downloaded. Pick it under Model, or leave Model blank.")),
                            Err(e) => (false, e),
                        });
                        m2.lock().unwrap().clear();
                        start_local_scan(&f2, &c2);
                        c2.request_repaint();
                    });
                }
            });
        }
        if ui.link(muted("More models at ollama.com/library").size(12.5)).clicked() {
            crate::local_ai::open_url("https://ollama.com/library");
        }
    });
    status_line(ui, slot);
}

impl eframe::App for QuietApp {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Whisper kept loaded for quick dictation ends with QuietFlow.
        crate::local_whisper::stop_server();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        self.handle_screenshot(ctx);
        self.apply_theme(ctx);
        self.background(ctx);

        if self.frames == 2 && self.start_minimized && self.screenshot.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        // Closing the window keeps QuietFlow in the tray when that's chosen.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            let to_tray = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.close_to_tray;
            if to_tray && crate::system::tray_running() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            } else {
                crate::system::remove_tray();
            }
        }

        let (phase, level, last_error, stage, muted_mic, preview, warn) = {
            let l = self.live.lock().unwrap_or_else(|e| e.into_inner());
            (l.phase.clone(), l.level, l.last_error.clone(), l.stage.clone(), l.muted, l.preview.clone(), l.warn.clone())
        };
        self.bar.push_level(level, matches!(phase, Phase::Recording { .. }));

        let locked = self.store.lock().unwrap_or_else(|e| e.into_inner()).locked;
        if locked || !ctx.input(|i| i.focused) {
            self.capturing = None;
        }
        if locked {
            self.unlock_screen(ctx);
            return;
        }

        self.sidebar(ctx);
        // A hidden recorder must never leave global shortcuts suspended.
        if let Some((slot, cap)) = &self.capturing {
            let visible = if slot.starts_with("transform:") {
                self.page == Page::Rewrites
            } else {
                self.page == Page::Settings && self.show_section("shortcuts")
            };
            if !visible || cap.elapsed() > Duration::from_secs(30) {
                self.capturing = None;
            }
        }
        egui::CentralPanel::default().frame(Frame::none().fill(bg()).inner_margin(Margin::symmetric(36.0, 28.0))).show(ctx, |ui| {
            if let Some(err) = &last_error {
                let mut dismiss = false;
                Frame::none().fill(warn_bg()).rounding(Rounding::same(10.0)).inner_margin(Margin::symmetric(14.0, 10.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("⚠").color(bad()));
                        ui.label(RichText::new(err).color(ink()));
                        if ui.small_button("Dismiss").clicked() {
                            dismiss = true;
                        }
                    });
                });
                if dismiss {
                    self.live.lock().unwrap_or_else(|e| e.into_inner()).last_error = None;
                }
                ui.add_space(10.0);
            }
            if self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.paused {
                let mut resume = false;
                Frame::none().fill(info_bg()).rounding(Rounding::same(10.0)).inner_margin(Margin::symmetric(14.0, 10.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("QuietFlow is paused: shortcuts don't start a dictation.").color(ink()));
                        resume = dark_button(ui, "Resume").clicked();
                    });
                });
                if resume {
                    self.store.lock().unwrap().settings.paused = false;
                    self.mark();
                }
                ui.add_space(10.0);
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let w = (ui.available_width() - 14.0).min(1000.0);
                ui.set_max_width(w);
                match self.page {
                    Page::Home => self.home(ui),
                    Page::Meetings => self.meetings_page(ui, ctx),
                    Page::Stats => self.stats_page(ui, ctx),
                    Page::Vocabulary => self.vocabulary_page(ui),
                    Page::Phrases => self.phrases_page(ui),
                    Page::Tone => self.tone_page(ui),
                    Page::Rewrites => self.rewrites_page(ui),
                    Page::Notepad => self.notepad_page(ui),
                    Page::Settings => self.settings(ui, ctx),
                    Page::Help => self.help(ui, ctx),
                    Page::BarPreview => {
                        let combo = self.ptt_label();
                        title(ui, "Floating bar", "How the bar at the bottom of the screen looks.");
                        card(ui, |ui| bar_preview(ui, &combo));
                    }
                }
            });
        });

        if self.screenshot.is_none() {
            let (show_bar, combo, position, size) = {
                let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
                (s.settings.show_bar && s.settings.bar_position != "none", hotkey::ptt_label(&s.settings), s.settings.bar_position.clone(), s.settings.bar_size.clone())
            };
            let hide_entirely = position == "none" && matches!(phase, Phase::Idle);
            if !hide_entirely {
                self.bar.show(
                    ctx,
                    crate::bar::BarInput {
                        phase: &phase,
                        stage: &stage,
                        tx: &self.tx,
                        idle_visible: show_bar,
                        combo: &combo,
                        muted: muted_mic,
                        preview: &preview,
                        warn: warn.as_deref(),
                        top: position == "top",
                        scale: match size.as_str() {
                            "small" => 0.85,
                            "large" => 1.25,
                            _ => 1.0,
                        },
                    },
                );
            }
            self.answer_card(ctx);
            self.onboarding(ctx);
        }
        self.toasts(ctx);

        // Keep-alive watchdog: if the dictation engine
        // stopped checking in, say so and start a fresh one so the shortcut keeps working.
        let stale = self.live.lock().unwrap_or_else(|e| e.into_inner()).heartbeat.elapsed() > Duration::from_secs(crate::controller::KEEPALIVE_SECS);
        if stale {
            let c2 = ctx.clone();
            let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c2.request_repaint());
            let tx = crate::controller::spawn(self.store.clone(), self.live.clone(), wake);
            *self.key_target.lock().unwrap_or_else(|e| e.into_inner()) = tx.clone();
            self.tx = tx;
            let mut l = self.live.lock().unwrap_or_else(|e| e.into_inner());
            l.heartbeat = Instant::now();
            l.phase = Phase::Idle;
            l.last_error = Some("The dictation engine stopped responding, so QuietFlow restarted it. Try again.".into());
        }

        // Pick up vocabulary words / saved phrases an AI app added through MCP.
        if self.dirty.is_none() && self.last_disk_check.elapsed() > Duration::from_secs(2) {
            self.last_disk_check = Instant::now();
            if store::changed_elsewhere() {
                let pw = self.store.lock().unwrap_or_else(|e| e.into_inner()).password.clone();
                let fresh = match pw {
                    Some(p) => Store::unlock(&p).ok(),
                    None => Some(Store::load()),
                };
                if let Some(f) = fresh.filter(|f| !f.locked) {
                    *self.store.lock().unwrap_or_else(|e| e.into_inner()) = f;
                }
            }
        }
        ctx.request_repaint_after(Duration::from_secs(2));

        if let Some(t) = self.dirty {
            if t.elapsed() > Duration::from_millis(700) {
                let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
                s.save();
                crate::providers::set_lockdown(s.settings.lockdown || crate::system::policy().lockdown);
                crate::providers::set_reasoning(&s.settings.reasoning);
                crate::local_whisper::set_models_folder(&s.settings.models_folder);
                crate::local_whisper::set_keep_loaded(s.settings.keep_whisper_loaded);
                crate::system::set_debug(s.settings.debug_log);
                self.dirty = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(750));
            }
        }
        if !matches!(phase, Phase::Idle) || crate::meetings::is_recording() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }
}

impl QuietApp {
    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.last_theme_check.elapsed() < Duration::from_secs(2) && self.applied_dark.is_some() {
            return;
        }
        self.last_theme_check = Instant::now();
        let choice = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.theme.clone();
        let dark = crate::theme::resolve(&choice);
        if self.applied_dark != Some(dark) {
            crate::theme::set_dark(dark);
            crate::theme::apply(ctx);
            self.applied_dark = Some(dark);
        }
    }

    /// Tray clicks, Claude Code's "finished" notes, the meeting recorder, the before/after request,
    /// coming to the front, and the microphone list.
    fn background(&mut self, ctx: &egui::Context) {
        for a in crate::system::take_tray_actions() {
            match a {
                crate::system::TrayAction::Open => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                crate::system::TrayAction::Dictate => {
                    let rec = matches!(self.live.lock().unwrap().phase, Phase::Recording { .. });
                    self.send(if rec { Cmd::UiStop } else { Cmd::UiStart });
                }
                crate::system::TrayAction::Pause => {
                    let mut s = self.store.lock().unwrap();
                    s.settings.paused = !s.settings.paused;
                    drop(s);
                    self.mark();
                }
                crate::system::TrayAction::Quit => {
                    self.quitting = true;
                    crate::system::remove_tray();
                    if let Some(s) = Some(self.store.lock().unwrap()) {
                        s.save();
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if self.last_inbox_check.elapsed() > Duration::from_secs(2) {
            self.last_inbox_check = Instant::now();
            let p = store::data_dir().join("agent-inbox.jsonl");
            if let Ok(t) = std::fs::read_to_string(&p) {
                let _ = std::fs::remove_file(&p);
                let speak = self.store.lock().unwrap().settings.speak_answers;
                for line in t.lines() {
                    let v: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
                    if let Some(msg) = v["text"].as_str() {
                        self.toast(ToastKind::Info, msg);
                        crate::system::notify("Claude Code", msg);
                        if speak {
                            crate::assistant::speak(msg);
                        }
                    }
                }
            }
            if self.last_mic_scan.elapsed() > Duration::from_secs(10) {
                // Plugged-in microphones show up without a restart.
                self.last_mic_scan = Instant::now();
                self.mics = mic_names();
            }
        }
        if crate::meetings::is_recording() {
            let st = self.store.lock().unwrap().settings.clone();
            crate::meetings::tick(&st);
        }
        let (show_compare, raise) = {
            let mut l = self.live.lock().unwrap();
            let r = (l.show_compare, l.raise);
            l.show_compare = false;
            l.raise = false;
            r
        };
        if show_compare {
            self.page = Page::Home;
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("compare_open"), true));
        }
        if show_compare || raise {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn unlock_screen(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(Frame::none().fill(bg()).inner_margin(Margin::same(60.0))).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(RichText::new("QuietFlow is locked").size(28.0).strong().color(ink()));
                ui.label(muted("Your history and settings are encrypted with a password. Type it to open them."));
                ui.add_space(12.0);
                let r = ui.add(egui::TextEdit::singleline(&mut self.unlock_pw).password(true).hint_text("Password").desired_width(280.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if dark_button(ui, "Unlock").clicked() || enter {
                    match Store::unlock(&self.unlock_pw) {
                        Ok(s) => {
                            *self.store.lock().unwrap() = s;
                            self.unlock_pw.clear();
                            self.unlock_err = None;
                        }
                        Err(e) => self.unlock_err = Some(e),
                    }
                }
                if let Some(e) = &self.unlock_err {
                    ui.label(RichText::new(e).color(bad()));
                }
                ui.add_space(8.0);
                ui.label(muted("Dictation keeps working while locked; it just isn't saved until you unlock.").size(12.5));
            });
        });
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let shots: Vec<Arc<egui::ColorImage>> = ctx.input(|i| {
            i.raw.events.iter().filter_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }).collect()
        });
        // The stats card (Stats → Save as a picture).
        if let (Some(rect), Some(img)) = (self.card_shot, shots.first()) {
            self.card_shot = None;
            let ppp = ctx.pixels_per_point();
            let [w, h] = img.size;
            let (x0, y0) = (((rect.left() * ppp) as usize).min(w), ((rect.top() * ppp) as usize).min(h));
            let (x1, y1) = (((rect.right() * ppp) as usize).min(w), ((rect.bottom() * ppp) as usize).min(h));
            let mut buf = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = img.pixels[y * w + x];
                    buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                }
            }
            let dir = dirs::picture_dir().or_else(dirs::desktop_dir).unwrap_or_default();
            let path = dir.join(format!("QuietFlow-stats-{}.png", Local::now().format("%Y-%m-%d")));
            match image::save_buffer(&path, &buf, (x1 - x0) as u32, (y1 - y0) as u32, image::ColorType::Rgba8) {
                Ok(()) => self.toast(ToastKind::Good, format!("Saved your stats card to {}", short_path(&path))),
                Err(e) => self.toast(ToastKind::Bad, format!("Couldn't save the picture: {e}")),
            }
            return;
        }
        let Some(path) = self.screenshot.clone() else { return };
        ctx.request_repaint();
        if self.frames >= 120 && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        if let Some(img) = shots.into_iter().next() {
            let [w, h] = img.size;
            let mut buf = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8) {
                eprintln!("screenshot failed: {e}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.frames > 600 {
            eprintln!("screenshot was not delivered");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("nav").exact_width(228.0).resizable(false).show_separator_line(false).frame(Frame::none().fill(sidebar()).inner_margin(Margin::symmetric(16.0, 22.0))).show(ctx, |ui| {
            let logo = self
                .logo
                .get_or_insert_with(|| {
                    let img = egui::ColorImage::from_rgba_unmultiplied([96, 96], &crate::icon_art::render_icon(96));
                    ctx.load_texture("quietflow-logo", img, egui::TextureOptions::LINEAR)
                })
                .clone();
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(&logo).fit_to_exact_size(Vec2::new(32.0, 32.0)));
                ui.label(RichText::new("QuietFlow").size(20.0).strong().color(ink()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Light / dark: a sun or moon button in the title bar.
                    let dark = is_dark();
                    if ui.add(egui::Button::new(if dark { "☀" } else { "🌙" }).frame(false)).on_hover_text(if dark { "Light theme" } else { "Dark theme" }).clicked() {
                        self.store.lock().unwrap().settings.theme = if dark { "light".into() } else { "dark".into() };
                        self.applied_dark = None;
                        self.last_theme_check = Instant::now() - Duration::from_secs(10);
                        self.mark();
                    }
                });
            });
            ui.add_space(14.0);
            let items: [(Page, &str, &str); 8] = [
                (Page::Home, "🏠", "Home"),
                (Page::Meetings, "⏺", "Meetings"),
                (Page::Rewrites, "✨", "Rewrites"),
                (Page::Notepad, "📝", "Notepad"),
                (Page::Stats, "📊", "Stats"),
                (Page::Tone, "🎨", "Tone"),
                (Page::Vocabulary, "📖", "Vocabulary"),
                (Page::Phrases, "✂", "Saved phrases"),
            ];
            for (page, icon, label) in items {
                self.nav_item(ui, page, icon, label);
            }
            // Push the card and Help/Settings to the bottom of the sidebar.
            // (The line under them names the talk keys and usually takes two rows.)
            ui.add_space((ui.available_height() - 258.0).max(12.0));
            Frame::none().fill(side_card()).rounding(Rounding::same(12.0)).inner_margin(Margin::same(14.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Your AI, your choice").strong().size(16.0).color(Color32::WHITE));
                ui.label(RichText::new("Speech and cleanup run on the services you pick, or on models on this computer.").size(12.5).color(Color32::from_rgb(0xC9, 0xC5, 0xBE)));
            });
            ui.add_space(8.0);
            self.nav_item(ui, Page::Help, "❓", "Help");
            self.nav_item(ui, Page::Settings, "⚙", "Settings");
            let combo = self.ptt_label();
            ui.label(muted(format!("{combo}: press and hold to dictate")).size(12.5));
            ui.label(muted(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(11.5));
        });
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, page: Page, icon: &str, label: &str) {
        let selected = self.page == page;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), egui::Sense::click());
        if selected {
            ui.painter().rect(rect, Rounding::same(10.0), card_c(), Stroke::new(1.0_f32, border()));
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, Rounding::same(10.0), hover());
        }
        let font = egui::FontId::proportional(15.0);
        ui.painter().text(rect.left_center() + Vec2::new(14.0, 0.0), egui::Align2::LEFT_CENTER, icon, font.clone(), if selected { ink() } else { muted_c() });
        ui.painter().text(rect.left_center() + Vec2::new(42.0, 0.0), egui::Align2::LEFT_CENTER, label, font, ink());
        if page == Page::Meetings && crate::meetings::is_recording() {
            ui.painter().circle_filled(rect.right_center() - Vec2::new(14.0, 0.0), 4.5, bad());
        }
        if resp.clicked() {
            self.page = page;
        }
        ui.add_space(2.0);
    }

    /// Pop-up notices in the top-right corner (first start, errors, reminders, finished meetings).
    fn toasts(&mut self, ctx: &egui::Context) {
        let enabled = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.toasts;
        let mut list = {
            let mut l = self.live.lock().unwrap_or_else(|e| e.into_inner());
            l.toasts.retain(|t| t.at.elapsed() < Duration::from_secs(if t.action.is_some() { 20 } else { 8 }));
            l.toasts.clone()
        };
        if !enabled {
            list.retain(|t| t.kind == ToastKind::Bad || t.action.is_some());
        }
        if list.is_empty() {
            return;
        }
        let mut close: Option<usize> = None;
        let mut act: Option<ToastAction> = None;
        egui::Area::new(egui::Id::new("qf_toasts")).anchor(egui::Align2::RIGHT_TOP, Vec2::new(-18.0, 18.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.set_max_width(360.0);
            for (i, t) in list.iter().enumerate() {
                let edge = match t.kind {
                    ToastKind::Good => good(),
                    ToastKind::Bad => bad(),
                    ToastKind::Info => accent(),
                };
                Frame::none().fill(card_c()).stroke(Stroke::new(1.0_f32, edge)).rounding(Rounding::same(12.0)).inner_margin(Margin::same(12.0)).shadow(egui::epaint::Shadow { offset: Vec2::new(0.0, 4.0), blur: 14.0, spread: 0.0, color: Color32::from_black_alpha(40) }).show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::Label::new(RichText::new(&t.text).color(ink())).wrap());
                    });
                    ui.horizontal(|ui| {
                        if let Some((label, a)) = &t.action {
                            if dark_button(ui, label).clicked() {
                                act = Some(a.clone());
                                close = Some(i);
                            }
                        }
                        if ui.small_button("Close").clicked() {
                            close = Some(i);
                        }
                    });
                });
                ui.add_space(6.0);
            }
        });
        if let Some(i) = close {
            let mut l = self.live.lock().unwrap();
            if let Some(t) = list.get(i) {
                l.toasts.retain(|x| !(x.at == t.at && x.text == t.text));
            }
        }
        if let Some(a) = act {
            match a {
                ToastAction::StartMeeting => {
                    self.page = Page::Meetings;
                    let st = self.store.lock().unwrap().settings.clone();
                    if st.meeting_consent_ack && !crate::system::policy().consent_each_time {
                        if let Err(e) = crate::meetings::start(&st, "") {
                            self.toast(ToastKind::Bad, e);
                        }
                    } else {
                        self.meeting_consent_open = true;
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                ToastAction::OpenPage(p) => {
                    self.page = Page::from_id(p);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
        }
    }

    /// The assistant's answer, on a card that floats above other apps.
    fn answer_card(&mut self, ctx: &egui::Context) {
        let Some(a) = self.live.lock().unwrap_or_else(|e| e.into_inner()).answer.clone() else { return };
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1920.0, 1080.0));
        let size = if self.answer_collapsed { Vec2::new(300.0, 56.0) } else { Vec2::new(480.0, 360.0) };
        let builder = egui::ViewportBuilder::default()
            .with_title("QuietFlow answer")
            .with_inner_size(size)
            .with_position(egui::pos2(monitor.x - size.x - 28.0, monitor.y - size.y - 120.0))
            .with_always_on_top()
            .with_decorations(false)
            .with_resizable(true)
            .with_taskbar(false);
        let mut close = false;
        let mut action: Option<&'static str> = None;
        let collapsed = self.answer_collapsed;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("quietflow_answer"), builder, |vctx, _| {
            egui::CentralPanel::default().frame(Frame::none().fill(card_c()).stroke(Stroke::new(1.0_f32, border())).rounding(Rounding::same(14.0)).inner_margin(Margin::same(14.0))).show(vctx, |ui| {
                if collapsed {
                    ui.horizontal(|ui| {
                        let first: String = a.text.chars().take(36).collect();
                        if ui.add(egui::Label::new(RichText::new(format!("{first}…")).color(ink())).sense(egui::Sense::click())).clicked() {
                            action = Some("expand");
                        }
                        if x_button(ui).on_hover_text("Close").clicked() {
                            close = true;
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    let name = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.assistant_name.clone();
                    ui.label(RichText::new(name).strong().color(accent()));
                    ui.label(muted(&a.question).size(12.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if x_button(ui).on_hover_text("Close").clicked() {
                            close = true;
                        }
                        if ui.small_button("–").on_hover_text("Make it small").clicked() {
                            action = Some("collapse");
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&a.text).color(ink()).size(15.0)).wrap().selectable(true));
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if a.confirm.is_some() {
                        if dark_button(ui, "Yes, delete").clicked() {
                            action = Some("yes");
                        }
                        if ui.button("No").clicked() {
                            action = Some("no");
                        }
                    } else {
                        if dark_button(ui, "Insert").on_hover_text("Type the answer where your cursor was").clicked() {
                            action = Some("insert");
                        }
                        if a.selection.is_some() && ui.button("Replace selection").clicked() {
                            action = Some("replace");
                        }
                        if ui.button("Copy").clicked() {
                            action = Some("copy");
                        }
                    }
                    let speaking = crate::assistant::speaking();
                    if ui.button(if speaking { "Stop reading" } else { "Read aloud" }).clicked() {
                        action = Some(if speaking { "stop" } else { "speak" });
                    }
                });
            });
        });
        match action {
            Some("collapse") => self.answer_collapsed = true,
            Some("expand") => self.answer_collapsed = false,
            Some("copy") => ctx.copy_text(a.text.clone()),
            Some("speak") => crate::assistant::speak(&a.text),
            Some("stop") => crate::assistant::stop_speaking(),
            Some("yes") => self.send(Cmd::Confirm(true)),
            Some("no") => self.send(Cmd::Confirm(false)),
            Some("insert") | Some("replace") => {
                let (hwnd, exe, text) = (a.hwnd, a.exe.clone(), a.text.clone());
                let opts = crate::controller::PasteOpts::default();
                std::thread::spawn(move || {
                    let _ = crate::controller::paste(hwnd, &exe, &text, &opts);
                });
                close = true;
            }
            _ => {}
        }
        if close {
            crate::assistant::stop_speaking();
            self.live.lock().unwrap().answer = None;
            self.answer_collapsed = false;
        }
    }

    /// The before/after view (its shortcut, or after a cleanup): what was said and what was typed.
    fn compare_card(&mut self, ui: &mut egui::Ui) {
        let open_id = egui::Id::new("compare_open");
        let open = ui.ctx().data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
        if !open {
            return;
        }
        let last = self.live.lock().unwrap().last.clone();
        let mut close = false;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                heading(ui, "Before and after");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Close").clicked() {
                        close = true;
                    }
                });
            });
            if last.after.is_empty() {
                ui.label(muted("Nothing to compare yet. Dictate, run a rewrite or use Voice edit first."));
                return;
            }
            ui.columns(2, |cols| {
                cols[0].label(RichText::new(if last.kind == "cleanup" { "What you said" } else { "Before" }).strong().color(muted_c()));
                soft_box(&mut cols[0], |ui| {
                    ui.add(egui::Label::new(RichText::new(&last.before).color(ink())).wrap().selectable(true));
                });
                cols[1].label(RichText::new("What was typed").strong().color(muted_c()));
                soft_box(&mut cols[1], |ui| {
                    ui.add(egui::Label::new(RichText::new(&last.after).color(ink())).wrap().selectable(true));
                });
            });
            ui.horizontal(|ui| {
                if dark_button(ui, "Keep it").clicked() {
                    close = true;
                }
                let recent = last.at.map(|t| t.elapsed() < Duration::from_secs(120)).unwrap_or(false);
                if recent && ui.button("Undo: use the original").on_hover_text("Undoes the paste in the app and types the original instead").clicked() {
                    self.send(Cmd::UiAction(BarAction::UseOriginal));
                    close = true;
                }
                if ui.button("Copy the original").clicked() {
                    ui.ctx().copy_text(last.before.clone());
                }
            });
        });
        ui.add_space(12.0);
        if close {
            ui.ctx().data_mut(|d| d.insert_temp(open_id, false));
        }
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        let combo = self.ptt_label();
        let (phase, level, muted_mic, mic, stage) = {
            let l = self.live.lock().unwrap_or_else(|e| e.into_inner());
            (l.phase.clone(), l.level, l.muted, l.microphone.clone(), l.stage.clone())
        };
        let heading = match &phase {
            Phase::Recording { .. } => "Listening",
            Phase::Processing { .. } => "Working on your words",
            _ => "Ready when you are",
        };
        title(ui, heading, &format!("Press and hold {combo}, say what you want to write, then let go."));
        self.compare_card(ui);
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());

        let speech_problem = providers::setup_problem(&store.settings.speech, true);
        let ai_problem = providers::setup_problem(&store.settings.cleanup, false);
        if speech_problem.is_some() || ai_problem.is_some() {
            let mut go = false;
            Frame::none().fill(info_bg()).rounding(Rounding::same(12.0)).inner_margin(Margin::same(16.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Connect your services to start").strong().color(ink()));
                if let Some(p) = &speech_problem {
                    ui.label(muted(format!("Speech: {p}")));
                }
                if let Some(p) = &ai_problem {
                    ui.label(muted(format!("AI cleanup: {p}")));
                }
                ui.add_space(4.0);
                if dark_button(ui, "Open settings").clicked() {
                    go = true;
                }
            });
            if go {
                self.page = Page::Settings;
                self.settings_tab = if speech_problem.is_some() { SettingsTab::Speech } else { SettingsTab::Cleanup };
            }
            ui.add_space(12.0);
        }

        // No AI found on this computer (cleanup turned off), or a local AI setup in progress.
        let setup_status = crate::local_ai::status();
        let off = store.settings.cleanup.preset == "off" && !store.settings.ai_notice_dismissed;
        if off || setup_status.is_some() {
            refresh_after_setup(&self.local_found, &self.models, ui.ctx());
            let (mut go, mut setup, mut dismiss) = (false, false, false);
            let busy = matches!(setup_status, Some((true, _)));
            Frame::none().fill(info_bg()).rounding(Rounding::same(12.0)).inner_margin(Margin::same(16.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if off {
                    ui.label(RichText::new("AI cleanup is off").strong().color(ink()));
                    ui.label(muted(
                        "QuietFlow didn't find an AI on this computer, so it types what Whisper hears (already tidied: no \
                         “um”s, repeats or false starts). Turn on free, private cleanup with one click, or use your Claude, \
                         ChatGPT or cloud account.",
                    ));
                    ui.add_space(4.0);
                }
                if let Some((working, msg)) = &setup_status {
                    ui.horizontal_wrapped(|ui| {
                        if *working {
                            ui.spinner();
                        }
                        let ok = *working || msg.starts_with('✔');
                        ui.add(egui::Label::new(RichText::new(msg).color(if ok { ink() } else { bad() })).wrap());
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if off && !busy && dark_button(ui, "Set up free local AI").clicked() {
                        setup = true;
                    }
                    if ui.button("Choose an AI in Settings").clicked() {
                        go = true;
                    }
                    if off && !busy && ui.button("Not now").clicked() {
                        dismiss = true;
                    }
                });
            });
            ui.add_space(12.0);
            if setup {
                let c2 = ui.ctx().clone();
                crate::local_ai::setup_in_background(self.store.clone(), move || c2.request_repaint());
            }
            if dismiss {
                store.settings.ai_notice_dismissed = true;
                drop(store);
                self.mark();
                return;
            }
            if go {
                self.page = Page::Settings;
                self.settings_tab = SettingsTab::Cleanup;
            }
        }

        // Stats.
        let week = week_words(&store);
        let total: usize = store.history.iter().map(|e| e.words).sum();
        let secs: f32 = store.history.iter().map(|e| e.secs).sum();
        let wpm = if secs > 1.0 { (total as f32 / (secs / 60.0)).round() as usize } else { 0 };
        let count = store.history.iter().filter(|e| !e.dismissed && !e.failed).count();
        ui.columns(3, |cols| {
            for (col, (label, value, note)) in cols.iter_mut().zip([
                (
                    "This week",
                    format!("{week}"),
                    "words dictated".to_string(),
                ),
                ("All time", format!("{total}"), format!("words in {count} dictations")),
                ("Speaking speed", if wpm > 0 { format!("{wpm}") } else { "–".into() }, "words per minute".to_string()),
            ]) {
                card(col, |ui| {
                    ui.label(muted(label).size(13.0));
                    ui.label(RichText::new(value).size(30.0).strong().color(ink()));
                    ui.label(muted(note).size(12.5));
                });
            }
        });
        ui.add_space(12.0);

        // Hands-free is explained only while it has keys.
        let hands_free = if store.settings.handsfree_keys.is_empty() {
            String::new()
        } else {
            format!(" For hands-free, press {} once to start listening and again to stop.", hotkey::chord_name(&store.settings.handsfree_keys))
        };
        card(ui, |ui| {
            let mut focus = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Try it here").strong().color(ink()));
                match &phase {
                    Phase::Recording { since, .. } => {
                        if dark_button(ui, "Finish").clicked() {
                            let _ = self.tx.send(Cmd::UiStop);
                            focus = true;
                        }
                        if ui.button("Cancel").clicked() {
                            let _ = self.tx.send(Cmd::UiCancel);
                        }
                        let secs = since.elapsed().as_secs();
                        ui.label(muted(format!("{}:{:02}", secs / 60, secs % 60)));
                        ui.add(egui::ProgressBar::new(level.sqrt().min(1.0)).desired_width(90.0).fill(accent()));
                        ui.label(muted(if muted_mic { "Muted" } else { &mic }).size(12.5));
                    }
                    Phase::Processing { .. } => {
                        ui.spinner();
                        ui.label(muted(&stage));
                    }
                    _ => {
                        if dark_button(ui, "Start dictation").clicked() {
                            let _ = self.tx.send(Cmd::UiStart);
                            focus = true;
                        }
                        if let Phase::Done { msg, .. } | Phase::Failed { msg, .. } = &phase {
                            ui.label(muted(msg).size(12.5));
                        }
                    }
                }
            });
            ui.label(muted(format!("Use the button or click in the box and hold {combo}.{hands_free} Esc cancels.")));
            let editor = ui.add(egui::TextEdit::multiline(&mut self.scratch).desired_rows(3).desired_width(f32::INFINITY).hint_text("Your words will appear here…"));
            if focus {
                editor.request_focus();
            }
        });
        ui.add_space(16.0);

        if !store.settings.save_history {
            card(ui, |ui| {
                ui.label(RichText::new("History is off").strong().color(ink()));
                ui.label(muted("Nothing you dictate is kept. Turn it back on in Settings → Privacy."));
            });
            return;
        }

        // History, with filters.
        let apps: Vec<String> = {
            let mut a: Vec<String> = store.history.iter().map(|e| e.app.clone()).filter(|a| !a.is_empty()).collect();
            a.sort();
            a.dedup();
            a
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("History").size(18.0).strong().color(ink()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("🔍 Search").desired_width(180.0));
                egui::ComboBox::from_id_salt("hist_mode").width(120.0).selected_text(mode_label(&self.history_mode)).show_ui(ui, |ui| {
                    for m in ["", "dictate", "command", "ask", "transform", "scratch", "failed", "cancelled"] {
                        ui.selectable_value(&mut self.history_mode, m.to_string(), mode_label(m));
                    }
                });
                egui::ComboBox::from_id_salt("hist_app").width(140.0).selected_text(if self.history_app.is_empty() { "All apps".to_string() } else { self.history_app.clone() }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.history_app, String::new(), "All apps");
                    for a in &apps {
                        ui.selectable_value(&mut self.history_app, a.clone(), a);
                    }
                });
            });
        });
        ui.add_space(6.0);

        if store.history.is_empty() {
            card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new("No dictations yet").strong().color(ink()));
                    ui.label(muted("Everything you dictate is kept here on your PC so you can copy it again."));
                    ui.add_space(10.0);
                });
            });
            return;
        }

        let q = self.search.to_lowercase();
        let mut delete = None;
        let mut retry = None;
        let mut play: Option<String> = None;
        let mut current_day = String::new();
        let mut shown = 0;
        Frame::none().fill(card_c()).stroke(Stroke::new(1.0_f32, border())).rounding(Rounding::same(14.0)).inner_margin(Margin::symmetric(18.0, 10.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, e) in store.history.iter().enumerate() {
                if !q.is_empty() && !e.text.to_lowercase().contains(&q) && !e.raw.to_lowercase().contains(&q) {
                    continue;
                }
                if !self.history_app.is_empty() && e.app != self.history_app {
                    continue;
                }
                let mode = if e.failed {
                    "failed"
                } else if e.dismissed {
                    "cancelled"
                } else if e.mode.is_empty() {
                    "dictate"
                } else {
                    e.mode.as_str()
                };
                if !self.history_mode.is_empty() && mode != self.history_mode {
                    continue;
                }
                shown += 1;
                if shown > 300 {
                    break;
                }
                let day = day_label(e.ts);
                if day != current_day {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&day).size(13.0).strong().color(muted_c()));
                    current_day = day;
                }
                ui.horizontal_top(|ui| {
                    let time = Local.timestamp_opt(e.ts, 0).single().map(|d| d.format("%-I:%M %p").to_string()).unwrap_or_default();
                    ui.add_sized([70.0, 20.0], egui::Label::new(muted(time).size(13.0)));
                    // Leave room for up to four buttons so the card never spills over.
                    let w = (ui.available_width() - 300.0).max(120.0);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.set_max_width(w);
                        if e.failed || e.dismissed {
                            let what = if e.failed { "Transcription failed" } else { "Cancelled recording" };
                            ui.label(RichText::new(format!("{what} · {:.0} s of audio kept", e.secs)).italics().color(muted_c()));
                        } else {
                            let r = ui.add(egui::Label::new(RichText::new(&e.text).color(ink())).wrap());
                            if e.raw != e.text && !e.raw.is_empty() {
                                r.on_hover_text(format!("You said: {}", e.raw));
                            }
                        }
                        if !e.app.is_empty() || mode != "dictate" {
                            let took = if e.ms == 0 {
                                String::new()
                            } else if e.polish_ms > 0 {
                                format!(" · ready in {:.1}s (speech {:.1}s, cleanup {:.1}s)", e.ms as f32 / 1000.0, e.speech_ms as f32 / 1000.0, e.polish_ms as f32 / 1000.0)
                            } else if e.speech_ms > 0 {
                                format!(" · ready in {:.1}s (speech {:.1}s, no AI wait)", e.ms as f32 / 1000.0, e.speech_ms as f32 / 1000.0)
                            } else {
                                format!(" · ready in {:.1}s", e.ms as f32 / 1000.0)
                            };
                            let m = if mode == "dictate" { String::new() } else { format!(" · {}", mode_label(mode)) };
                            ui.label(muted(format!("{} · {} words{took}{m}", e.app, e.words)).size(12.0));
                        }
                    });
                    // The buttons line up at the right edge (added right to left).
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if !e.audio.is_empty() && ui.small_button("Play").on_hover_text("Play the recording").clicked() {
                            play = Some(e.audio.clone());
                        }
                        if e.failed || e.dismissed {
                            if !e.audio.is_empty() && ui.small_button("Transcribe").on_hover_text("Turn this recording into text").clicked() {
                                retry = Some(e.ts);
                            }
                        } else {
                            if !e.raw.is_empty() && e.raw != e.text && ui.small_button("Said").on_hover_text("Copy what you said, before cleanup").clicked() {
                                ui.ctx().copy_text(e.raw.clone());
                            }
                            if ui.small_button("📋").on_hover_text("Copy").clicked() {
                                ui.ctx().copy_text(e.text.clone());
                            }
                        }
                        if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                            delete = Some(i);
                        }
                    });
                });
                ui.separator();
            }
        });
        if let Some(a) = play {
            match audio::read_wav(&store::audio_dir().join(&a)) {
                Ok((s, r)) => audio::play(s, r),
                Err(e) => self.toast(ToastKind::Bad, format!("Couldn't play it: {e}")),
            }
        }
        if let Some(ts) = retry {
            self.send(Cmd::Retry(ts));
        }
        if let Some(i) = delete {
            store.history.remove(i);
            store.prune();
            drop(store);
            self.mark();
        }
    }

    fn vocabulary_page(&mut self, ui: &mut egui::Ui) {
        title(ui, "Vocabulary", "Names and terms to get exactly right. The speech engine gets them as hints, a word that only sounds like one of them is put right, and the AI is told how to spell them.");
        let mut changed = false;
        {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.new_word).hint_text("Add a word, e.g. Kubernetes").desired_width(320.0));
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (dark_button(ui, "Add word").clicked() || enter) && !self.new_word.trim().is_empty() {
                        let w = self.new_word.trim().to_string();
                        if !store.dictionary.contains(&w) {
                            store.dictionary.push(w);
                        }
                        self.new_word.clear();
                        changed = true;
                    }
                });
                ui.add_space(8.0);
                if store.dictionary.is_empty() {
                    ui.label(muted("No words yet."));
                }
                let mut remove = None;
                ui.horizontal_wrapped(|ui| {
                    for (i, w) in store.dictionary.iter().enumerate() {
                        if chip(ui, w) {
                            remove = Some(i);
                        }
                    }
                });
                if let Some(i) = remove {
                    store.dictionary.remove(i);
                    changed = true;
                }
                ui.add_space(6.0);
                changed |= ui.checkbox(&mut store.settings.sound_match, "Match by sound, so a misheard name still comes out right (“Carla” → “Karla”)").changed();
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                heading(ui, "Say this, type that");
                ui.label(muted("Replacement rules: whole words, any capitals, several words allowed (“q flow” → “QuietFlow”, “my address” → “12 Oak Street”)."));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_from).hint_text("When I say…").desired_width(220.0));
                    arrow(ui);
                    ui.add(egui::TextEdit::singleline(&mut self.new_to).hint_text("…type this").desired_width(260.0));
                    if dark_button(ui, "Add").clicked() && !self.new_from.trim().is_empty() && !self.new_to.trim().is_empty() {
                        store.replacements.push(Replacement { from: self.new_from.trim().into(), to: self.new_to.trim().into() });
                        self.new_from.clear();
                        self.new_to.clear();
                        changed = true;
                    }
                });
                let mut remove = None;
                for (i, r) in store.replacements.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("“{}”", r.from)).color(ink()));
                        arrow(ui);
                        ui.label(RichText::new(&r.to).color(ink()).strong());
                        if ui.small_button("🗑").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    store.replacements.remove(i);
                    changed = true;
                }
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                heading(ui, "Teach a correction");
                ui.label(muted("Does QuietFlow keep getting a word wrong? Teach it the right one here. Your earlier dictations are corrected too, and from now on it comes out as you entered it."));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.fix_wrong).hint_text("Heard as…").desired_width(200.0));
                    arrow(ui);
                    ui.add(egui::TextEdit::singleline(&mut self.fix_right).hint_text("Should be…").desired_width(200.0));
                    if dark_button(ui, "Teach").clicked() && !self.fix_wrong.trim().is_empty() && !self.fix_right.trim().is_empty() {
                        let (wrong, right) = (self.fix_wrong.trim().to_string(), self.fix_right.trim().to_string());
                        let rule = [Replacement { from: wrong.clone(), to: right.clone() }];
                        let o = crate::cleanup::Opts { replacements: &rule, sound_match: false, code_syntax: false, symbols: false, inline: false, ..Default::default() };
                        let mut fixed = 0;
                        for e in store.history.iter_mut() {
                            let t = crate::cleanup::finish(&e.text, &o);
                            if t != e.text {
                                e.text = t;
                                fixed += 1;
                            }
                        }
                        if !store.replacements.iter().any(|r| r.from.eq_ignore_ascii_case(&wrong)) {
                            store.replacements.push(Replacement { from: wrong, to: right.clone() });
                        }
                        if !store.dictionary.contains(&right) && !right.contains(' ') {
                            store.dictionary.push(right);
                        }
                        self.fix_wrong.clear();
                        self.fix_right.clear();
                        changed = true;
                        self.live.lock().unwrap_or_else(|e| e.into_inner()).toast(ToastKind::Good, format!("Corrected in {fixed} earlier dictation{}, and from now on.", if fixed == 1 { "" } else { "s" }));
                    }
                });
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                heading(ui, "Never type these");
                ui.label(muted("Words or phrases left out of everything QuietFlow types."));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_filter).hint_text("A word or phrase").desired_width(260.0));
                    if dark_button(ui, "Add").clicked() && !self.new_filter.trim().is_empty() {
                        store.filters.push(self.new_filter.trim().into());
                        self.new_filter.clear();
                        changed = true;
                    }
                });
                let mut remove = None;
                ui.horizontal_wrapped(|ui| {
                    for (i, w) in store.filters.iter().enumerate() {
                        if chip(ui, w) {
                            remove = Some(i);
                        }
                    }
                });
                if let Some(i) = remove {
                    store.filters.remove(i);
                    changed = true;
                }
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                heading(ui, "Add many at once, or share");
                ui.label(muted("Paste many words at once (one per line, or “said,written” pairs), or share your vocabulary and saved phrases as a file."));
                ui.add(egui::TextEdit::multiline(&mut self.bulk_words).desired_rows(3).desired_width(f32::INFINITY).hint_text("Kubernetes\nq flow,QuietFlow\n…"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Add these").clicked() {
                        let (mut words, mut rules) = (0, 0);
                        for line in self.bulk_words.lines().map(str::trim).filter(|l| !l.is_empty()) {
                            match line.split_once(',') {
                                Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
                                    store.replacements.push(Replacement { from: a.trim().trim_matches('"').into(), to: b.trim().trim_matches('"').into() });
                                    rules += 1;
                                }
                                _ => {
                                    let w = line.trim_matches('"').to_string();
                                    if !store.dictionary.contains(&w) {
                                        store.dictionary.push(w);
                                        words += 1;
                                    }
                                }
                            }
                        }
                        self.bulk_words.clear();
                        changed = true;
                        *self.misc.lock().unwrap() = Some((true, format!("✔ Added {words} words and {rules} rules")));
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.import_path).hint_text("…or the path of a file").desired_width(240.0));
                    if ui.button("Add from a file").clicked() {
                        let msg = import_personal(&mut store, &self.import_path);
                        *self.misc.lock().unwrap() = Some(msg);
                        changed = true;
                    }
                    if ui.button("Export to a file").clicked() {
                        let msg = export_personal(&store);
                        *self.misc.lock().unwrap() = Some(msg);
                    }
                });
                status_line(ui, &self.misc);
            });
        }
        if changed {
            self.mark();
        }
    }

    fn phrases_page(&mut self, ui: &mut egui::Ui) {
        title(ui, "Saved phrases", "Phrases with a spoken cue. Say the cue, such as “my calendar link”, and the phrase is typed.");
        let mut changed = false;
        {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_cue).hint_text("When I say…").desired_width(200.0));
                    arrow(ui);
                    ui.add(egui::TextEdit::singleline(&mut self.new_snippet).hint_text("…type this").desired_width(ui.available_width() - 110.0));
                    if dark_button(ui, "Add").clicked() && !self.new_cue.trim().is_empty() && !self.new_snippet.trim().is_empty() {
                        store.snippets.push(Snippet { cue: self.new_cue.trim().into(), text: self.new_snippet.clone() });
                        self.new_cue.clear();
                        self.new_snippet.clear();
                        changed = true;
                    }
                });
            });
            ui.add_space(10.0);
            if store.snippets.is_empty() {
                // Examples to start from: a plain row each (the cue, the text, and "Use" to fill the boxes).
                card(ui, |ui| {
                    ui.label(RichText::new("Give a phrase a short spoken cue. Say the cue and the whole phrase is typed.").color(ink()));
                    ui.add_space(6.0);
                    for (cue, text) in [
                        ("work email", "you@example.com"),
                        ("booking link", "https://cal.example.com/me"),
                        ("thank you note", "Thanks so much for your help with this. I really appreciate it."),
                        ("meeting follow-up", "Good talking with you today. Here is a short summary of what we agreed."),
                    ] {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(Vec2::new(170.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_width(170.0);
                                ui.add(egui::Label::new(RichText::new(cue).strong().color(ink())).truncate());
                            });
                            let w = (ui.available_width() - 64.0).max(120.0);
                            ui.allocate_ui_with_layout(Vec2::new(w, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_width(w);
                                ui.add(egui::Label::new(muted(text)).truncate());
                            });
                            if ui.small_button("Use").on_hover_text("Puts this example in the boxes above").clicked() {
                                self.new_cue = cue.to_string();
                                self.new_snippet = text.to_string();
                            }
                        });
                    }
                });
            }
            let mut remove = None;
            for (i, s) in store.snippets.iter().enumerate() {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("“{}”", s.cue)).strong().color(ink()));
                        arrow(ui);
                        ui.add(egui::Label::new(RichText::new(&s.text).color(ink())).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("🗑").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
            if let Some(i) = remove {
                store.snippets.remove(i);
                changed = true;
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.import_path).hint_text("The path of a file made with Export").desired_width(260.0));
                if ui.button("Add from a file").clicked() {
                    let msg = import_personal(&mut store, &self.import_path);
                    *self.misc.lock().unwrap() = Some(msg);
                    changed = true;
                }
                if ui.button("Export vocabulary and saved phrases").clicked() {
                    let msg = export_personal(&store);
                    *self.misc.lock().unwrap() = Some(msg);
                }
            });
            status_line(ui, &self.misc);
        }
        if changed {
            self.mark();
        }
    }

    fn tone_page(&mut self, ui: &mut egui::Ui) {
        title(ui, "Tone", "How much the AI may change your words, the tone it writes in for each group of apps, and rules for single apps.");
        let mut changed = false;
        {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            card(ui, |ui| {
                heading(ui, "Cleanup");
                ui.horizontal_wrapped(|ui| {
                    for (id, label, _) in LEVELS {
                        if ui.selectable_label(store.settings.level == *id, *label).clicked() {
                            store.settings.level = id.to_string();
                            changed = true;
                        }
                    }
                });
                let desc = LEVELS.iter().find(|l| l.0 == store.settings.level).map(|l| l.2).unwrap_or("");
                ui.label(muted(desc));
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Run the AI cleanup"));
                    for (id, label) in [("always", "on every dictation"), ("shortcut", "only with its own shortcut")] {
                        if ui.selectable_label(store.settings.cleanup_when == id, label).clicked() {
                            store.settings.cleanup_when = id.into();
                            changed = true;
                        }
                    }
                });
                if store.settings.cleanup_when == "shortcut" {
                    ui.label(muted("Ordinary dictation is typed with only QuietFlow's own tidy-up. Set the cleanup shortcut in Settings → General.").size(12.5));
                }
                if store.settings.cleanup.preset == "off" {
                    ui.label(RichText::new("AI cleanup is off in Settings, so QuietFlow's own tidy-up is used.").color(bad()));
                }
            });
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                for (ci, (name, apps)) in CATEGORIES.iter().enumerate() {
                    let col = &mut cols[ci % 2];
                    card(col, |ui| {
                        ui.label(RichText::new(*name).size(17.0).strong().color(ink()));
                        ui.label(muted(*apps).size(12.5));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for (tid, tlabel, _) in TONES {
                                if ui.selectable_label(store.settings.tones[ci] == *tid, *tlabel).clicked() {
                                    store.settings.tones[ci] = tid.to_string();
                                    changed = true;
                                }
                            }
                        });
                        let about = TONES.iter().find(|t| t.0 == store.settings.tones[ci]).map(|t| t.2).unwrap_or("");
                        ui.label(muted(about));
                        ui.add_space(2.0);
                        changed |= ui.add(egui::TextEdit::multiline(&mut store.settings.custom_styles[ci]).desired_rows(1).desired_width(f32::INFINITY).hint_text("Your own instructions (optional), e.g. “sign off with –A”")).changed();
                    });
                    col.add_space(10.0);
                }
            });
            card(ui, |ui| {
                heading(ui, "About how you speak");
                ui.label(muted("Tell the AI about your accent, a stutter, or words you use as filler, and paste a sample of your writing for the AI to match."));
                changed |= ui.add(egui::TextEdit::multiline(&mut store.settings.speech_notes).desired_rows(2).desired_width(f32::INFINITY).hint_text("e.g. I say “like” a lot as filler; I sometimes repeat the first word.")).changed();
                changed |= ui.add(egui::TextEdit::multiline(&mut store.settings.writing_samples).desired_rows(3).desired_width(f32::INFINITY).hint_text("A few sentences you wrote yourself (optional)")).changed();
                changed |= ui.checkbox(&mut store.settings.use_context, "Let the AI see the app's name and window title, so names shown on screen come out correctly").changed();
                ui.horizontal(|ui| {
                    ui.label(muted("Write the result in"));
                    egui::ComboBox::from_id_salt("out_lang").selected_text(if store.settings.output_language.is_empty() { "the language I speak".to_string() } else { store.settings.output_language.clone() }).show_ui(ui, |ui| {
                        if ui.selectable_label(store.settings.output_language.is_empty(), "the language I speak").clicked() {
                            store.settings.output_language.clear();
                            changed = true;
                        }
                        for (_, n) in crate::languages::LANGUAGES {
                            if ui.selectable_label(store.settings.output_language == *n, *n).clicked() {
                                store.settings.output_language = n.to_string();
                                changed = true;
                            }
                        }
                    });
                });
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                heading(ui, "Rules for single apps and websites");
                ui.label(muted("Matched against the program name and the window title (so a website's name works in a browser). Blank choices use your normal settings."));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.rule_new).hint_text("App or website, e.g. slack or github.com").desired_width(300.0));
                    if dark_button(ui, "Add rule").clicked() && !self.rule_new.trim().is_empty() {
                        store.settings.app_rules.push(store::AppRule { matches: self.rule_new.trim().into(), ..Default::default() });
                        self.rule_new.clear();
                        changed = true;
                    }
                });
                let transforms: Vec<String> = store.transforms.iter().map(|t| t.name.clone()).collect();
                let mut remove = None;
                for (i, r) in store.settings.app_rules.iter_mut().enumerate() {
                    soft_box(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&r.matches).strong().color(ink()));
                            let pick = |ui: &mut egui::Ui, id: String, value: &mut String, options: &[(&str, &str)]| -> bool {
                                let mut ch = false;
                                let cur = options.iter().find(|o| o.0 == value).map(|o| o.1).unwrap_or("default");
                                egui::ComboBox::from_id_salt(id).selected_text(cur).show_ui(ui, |ui| {
                                    for (v, l) in options {
                                        if ui.selectable_label(value == v, *l).clicked() {
                                            *value = v.to_string();
                                            ch = true;
                                        }
                                    }
                                });
                                ch
                            };
                            let mut levels: Vec<(&str, &str)> = vec![("", "cleanup: default")];
                            levels.extend(LEVELS.iter().map(|l| (l.0, l.1)));
                            changed |= pick(ui, format!("rl{i}"), &mut r.level, &levels);
                            let mut tones: Vec<(&str, &str)> = vec![("", "tone: default")];
                            tones.extend(TONES.iter().map(|t| (t.0, t.1)));
                            changed |= pick(ui, format!("rt{i}"), &mut r.tone, &tones);
                            changed |= pick(ui, format!("ro{i}"), &mut r.output, &[("", "typing: default"), ("paste", "paste"), ("type", "type key by key"), ("copy", "copy only")]);
                            let mut tr: Vec<(&str, &str)> = vec![("", "no rewrite")];
                            tr.extend(transforms.iter().map(|t| (t.as_str(), t.as_str())));
                            changed |= pick(ui, format!("rx{i}"), &mut r.transform, &tr);
                            changed |= pick(ui, format!("rd{i}"), &mut r.deliver, &[("", "type it"), ("webhook", "send to my webhook"), ("program", "send to my program")]);
                            changed |= ui.checkbox(&mut r.enter, "press Enter after").changed();
                            if ui.small_button("🗑").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = remove {
                    store.settings.app_rules.remove(i);
                    changed = true;
                }
            });
        }
        if changed {
            self.mark();
        }
    }
}

/// A JSON file with the vocabulary, replacements, never-typed words and saved phrases (on the Desktop).
fn export_personal(s: &Store) -> (bool, String) {
    let v = serde_json::json!({
        "quietflow": "vocabulary-v1",
        "vocabulary": s.dictionary,
        "replacements": s.replacements,
        "filters": s.filters,
        "phrases": s.snippets,
    });
    let dir = dirs::desktop_dir().or_else(dirs::home_dir).unwrap_or_default();
    let path = dir.join("QuietFlow-vocabulary.json");
    match std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default()) {
        Ok(()) => (true, format!("✔ Saved {}", short_path(&path))),
        Err(e) => (false, e.to_string()),
    }
}

fn import_personal(s: &mut Store, path: &str) -> (bool, String) {
    let p = PathBuf::from(path.trim().trim_matches('"'));
    let Ok(text) = std::fs::read_to_string(&p) else { return (false, "Couldn't read that file.".into()) };
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
        let mut n = 0;
        // Files exported by earlier versions name the two lists "dictionary" and "snippets".
        for w in v["vocabulary"].as_array().into_iter().chain(v["dictionary"].as_array()).flatten().filter_map(|w| w.as_str()) {
            if !s.dictionary.iter().any(|x| x == w) {
                s.dictionary.push(w.into());
                n += 1;
            }
        }
        for r in v["replacements"].as_array().into_iter().flatten() {
            if let (Some(a), Some(b)) = (r["from"].as_str(), r["to"].as_str()) {
                s.replacements.push(Replacement { from: a.into(), to: b.into() });
                n += 1;
            }
        }
        for f in v["filters"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) {
            s.filters.push(f.into());
            n += 1;
        }
        for sn in v["phrases"].as_array().into_iter().chain(v["snippets"].as_array()).flatten() {
            if let (Some(c), Some(t)) = (sn["cue"].as_str(), sn["text"].as_str()) {
                if !s.snippets.iter().any(|x| x.cue == c) {
                    s.snippets.push(Snippet { cue: c.into(), text: t.into() });
                    n += 1;
                }
            }
        }
        return (true, format!("✔ Added {n} items"));
    }
    // CSV or one word per line.
    let mut n = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.split_once(',') {
            Some((a, b)) => s.replacements.push(Replacement { from: a.trim().trim_matches('"').into(), to: b.trim().trim_matches('"').into() }),
            None => s.dictionary.push(line.trim_matches('"').into()),
        }
        n += 1;
    }
    (true, format!("✔ Added {n} lines"))
}

#[cfg(test)]
mod picker_tests {
    use super::*;

    #[test]
    fn search_is_word_order_independent_and_case_insensitive() {
        assert!(model_matches("gpt-6.3-astra", "", "Astra 6.3"));
        assert!(model_matches("claude-opus-5-5", "Claude Opus 5.5", "5.5 OPUS"));
        assert!(!model_matches("gpt-6.2-astra", "", "Astra 6.3"));
    }

    #[test]
    fn changing_a_key_refreshes_the_list_but_choosing_a_model_does_not() {
        let mut cfg = store::ServiceCfg { preset: "openai".into(), api_key: "account-a".into(), ..Default::default() };
        let key = model_key(&cfg, false);
        cfg.model = "gpt-6.3-astra".into();
        assert!(key == model_key(&cfg, false));
        assert!(key != model_key(&cfg, true));
        cfg.api_key = "account-b".into();
        assert!(key != model_key(&cfg, false));
    }
}
