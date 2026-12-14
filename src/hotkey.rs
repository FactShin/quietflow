//! Global shortcuts.
//!
//! Windows feeds keyboard and mouse transitions into the same shortcut matcher
//! as the periodic key-state check. Polling also runs on macOS and Linux.
//! Windows consumes tap shortcuts with ordinary keys, Esc while recording,
//! Space while muting and assigned mouse buttons.
//!
//! The defaults are in `store::Settings::default` and `DEFAULT_COMBO` below.

use crate::store::Store;
use crate::winapi::{key_down, mask_shortcut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Poll interval.
pub const POLL_MS: u64 = 15;
/// A press of the talk key shorter than this is a tap (one-key hold-or-tap, double-tap).
pub const TAP_MS: u64 = 280;
/// A hold that grows into a longer shortcut this soon switches to it (the talk keys, then one more).
pub const SWITCH_MS: u64 = 450;

/// Windows virtual-key codes, used for shortcuts on every system.
pub mod vk {
    pub const MBUTTON: i32 = 0x04;
    pub const XBUTTON1: i32 = 0x05;
    pub const XBUTTON2: i32 = 0x06;
    pub const BACK: i32 = 0x08;
    pub const TAB: i32 = 0x09;
    pub const ENTER: i32 = 0x0D;
    pub const SHIFT: i32 = 0x10;
    pub const CTRL: i32 = 0x11;
    pub const ALT: i32 = 0x12;
    pub const CAPS: i32 = 0x14;
    pub const ESC: i32 = 0x1B;
    pub const SPACE: i32 = 0x20;
    pub const DELETE: i32 = 0x2E;
    pub const WIN: i32 = 0x5B;
    pub const RWIN: i32 = 0x5C;
    pub const F1: i32 = 0x70;
    pub const F9: i32 = 0x78;
    pub const F12: i32 = 0x7B;
    pub const LSHIFT: i32 = 0xA0;
    pub const RSHIFT: i32 = 0xA1;
    pub const LCTRL: i32 = 0xA2;
    pub const RCTRL: i32 = 0xA3;
    pub const LALT: i32 = 0xA4;
    pub const RALT: i32 = 0xA5;
}

/// "Custom…": the hold-to-talk keys come from `Settings::ptt_keys`.
pub const CUSTOM_COMBO: u8 = 255;
/// The hold-to-talk preset a new installation starts with.
pub const DEFAULT_COMBO: u8 = if cfg!(target_os = "macos") { 1 } else { 10 };

/// The keys of that preset.
pub fn default_ptt_keys() -> Vec<i32> {
    if cfg!(target_os = "macos") {
        vec![vk::CTRL, vk::ALT]
    } else {
        vec![vk::SHIFT, vk::WIN]
    }
}

/// Hold-to-talk presets: (id, label, keys), the default first. The id is what the settings file stores.
pub fn combos() -> Vec<(u8, &'static str, Vec<i32>)> {
    use vk::*;
    let mut v: Vec<(u8, &'static str, Vec<i32>)> = if cfg!(target_os = "macos") {
        vec![
            (1, "Ctrl + Option", vec![CTRL, ALT]),
            (2, "Ctrl + Shift", vec![CTRL, SHIFT]),
            (3, "Right Option", vec![RALT]),
            (4, "Right Ctrl", vec![RCTRL]),
            (5, "F9", vec![F9]),
            (7, "Right Shift", vec![RSHIFT]),
        ]
    } else if cfg!(target_os = "linux") {
        vec![
            (1, "Ctrl + Alt", vec![CTRL, ALT]),
            (2, "Ctrl + Shift", vec![CTRL, SHIFT]),
            (3, "Right Alt", vec![RALT]),
            (4, "Right Ctrl", vec![RCTRL]),
            (5, "F9", vec![F9]),
            (7, "Right Shift", vec![RSHIFT]),
            (10, "Super + Shift", vec![SHIFT, WIN]),
        ]
    } else {
        vec![
            (1, "Ctrl + Alt", vec![CTRL, ALT]),
            (2, "Ctrl + Shift", vec![CTRL, SHIFT]),
            (3, "Right Alt", vec![RALT]),
            (4, "Right Ctrl", vec![RCTRL]),
            (5, "F9", vec![F9]),
            (7, "Right Shift", vec![RSHIFT]),
            (8, "Mouse back button", vec![XBUTTON1]),
            (9, "Mouse forward button", vec![XBUTTON2]),
            (10, "Win + Shift", vec![SHIFT, WIN]),
        ]
    };
    v.sort_by_key(|c| (c.0 != DEFAULT_COMBO, c.0));
    v
}

/// The hold-to-talk keys in use.
pub fn ptt_keys(s: &crate::store::Settings) -> Vec<i32> {
    if s.ptt_combo == CUSTOM_COMBO && !s.ptt_keys.is_empty() {
        return s.ptt_keys.clone();
    }
    combos().into_iter().find(|c| c.0 == s.ptt_combo).map(|c| c.2).unwrap_or_else(default_ptt_keys)
}

/// The name of the hold-to-talk keys in use, such as "Win + Shift".
pub fn ptt_label(s: &crate::store::Settings) -> String {
    chord_name(&ptt_keys(s))
}

pub fn is_modifier(k: i32) -> bool {
    class_of(k).is_some()
}

pub fn is_mouse(k: i32) -> bool {
    matches!(k, vk::MBUTTON | vk::XBUTTON1 | vk::XBUTTON2)
}

/// A key's name as people see it on their keyboard.
pub fn key_name(k: i32) -> String {
    use vk::*;
    let mac = cfg!(target_os = "macos");
    let linux = cfg!(target_os = "linux");
    match k {
        CTRL | LCTRL => "Ctrl".into(),
        RCTRL => "Right Ctrl".into(),
        SHIFT | LSHIFT => "Shift".into(),
        RSHIFT => "Right Shift".into(),
        ALT | LALT => (if mac { "Option" } else { "Alt" }).into(),
        RALT => (if mac { "Right Option" } else { "Right Alt" }).into(),
        WIN | RWIN => (if mac { "Cmd" } else if linux { "Super" } else { "Win" }).into(),
        SPACE => "Space".into(),
        ENTER => "Enter".into(),
        TAB => "Tab".into(),
        ESC => "Esc".into(),
        BACK => "Backspace".into(),
        DELETE => "Delete".into(),
        CAPS => "Caps Lock".into(),
        MBUTTON => "Middle mouse button".into(),
        XBUTTON1 => "Mouse back button".into(),
        XBUTTON2 => "Mouse forward button".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x2D => "Insert".into(),
        0x30..=0x39 | 0x41..=0x5A => ((k as u8) as char).to_string(),
        F1..=0x87 => format!("F{}", k - F1 + 1),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        other => format!("Key {other:#04x}"),
    }
}

pub fn chord_name(keys: &[i32]) -> String {
    if keys.is_empty() {
        return "not set".into();
    }
    let mut k = keys.to_vec();
    // Modifiers first, in the usual order.
    let rank = |x: &i32| match class_of(*x) {
        Some(Class::Ctrl) => 0,
        Some(Class::Win) => 1,
        Some(Class::Alt) => 2,
        Some(Class::Shift) => 3,
        None => 4,
    };
    k.sort_by_key(rank);
    k.iter().map(|x| key_name(*x)).collect::<Vec<_>>().join(" + ")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Shift,
    Ctrl,
    Alt,
    Win,
}

fn class_of(k: i32) -> Option<Class> {
    use vk::*;
    match k {
        SHIFT | LSHIFT | RSHIFT => Some(Class::Shift),
        CTRL | LCTRL | RCTRL => Some(Class::Ctrl),
        ALT | LALT | RALT => Some(Class::Alt),
        WIN | RWIN => Some(Class::Win),
        _ => None,
    }
}

/// Windows sends side-specific keys to the hook before updating GetAsyncKeyState.
/// Overlay just that transition on the live keyboard. Polls use the same mapping
/// with no override, so either Shift and either Windows key work in a chord.
fn key_state(k: i32, edge: Option<(i32, bool)>, read: &dyn Fn(i32) -> bool) -> bool {
    use vk::*;
    let physical = |key| match edge {
        Some((changed, pressed)) if changed == key => pressed,
        _ => read(key),
    };
    let (left, right) = match k {
        SHIFT => (LSHIFT, RSHIFT),
        CTRL => (LCTRL, RCTRL),
        ALT => (LALT, RALT),
        WIN => (WIN, RWIN),
        _ => return physical(k),
    };
    if let Some((changed, pressed)) = edge {
        if changed == left || changed == right {
            return physical(left) || physical(right);
        }
        if changed == k {
            return pressed;
        }
    }
    // The Unix backends already map the generic VKs to both sides.
    read(k) || match k {
        WIN => read(RWIN),
        _ if cfg!(windows) => read(left) || read(right),
        _ => false,
    }
}

fn down(k: i32) -> bool {
    key_state(k, None, &key_down)
}

fn all_down(keys: &[i32], is_down: &dyn Fn(i32) -> bool) -> bool {
    !keys.is_empty() && keys.iter().all(|k| is_down(*k))
}

/// AltGr can report a synthetic Ctrl alongside Right Alt.
fn modifiers_match(keys: &[i32], is_down: &dyn Fn(i32) -> bool) -> bool {
    [vk::SHIFT, vk::CTRL, vk::ALT, vk::WIN].iter().all(|&k| {
        keys.iter().any(|&x| class_of(x) == class_of(k))
            || (k == vk::CTRL && keys.contains(&vk::RALT))
            || !is_down(k)
    })
}

fn chord_down_with(keys: &[i32], is_down: &dyn Fn(i32) -> bool) -> bool {
    all_down(keys, is_down) && modifiers_match(keys, is_down)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    Dictate,
    Command,
    Ask,
    /// Dictate with AI cleanup (when cleanup runs only on its own shortcut).
    Cleanup,
    /// Dictate into the Notepad.
    Scratch,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyEvent {
    Down(Hold),
    Up(Hold, u64),
    /// The hold grew into a longer shortcut within a moment (the talk keys, then one more key → Voice edit).
    Switch(Hold),
    /// The hands-free shortcut was pressed: start listening, or stop.
    HandsFree,
    /// Space pressed or let go during hands-free (mute while thinking).
    Space(bool),
    Escape,
    PasteLast,
    CopyLast,
    PasteRaw,
    BeforeAfter,
    TogglePause,
    NextLanguage,
    Bookmark,
    Transform(usize),
}

#[derive(Clone, Default)]
pub struct Config {
    holds: Vec<(Hold, Vec<i32>)>,
    taps: Vec<(KeyEvent, Vec<i32>)>,
    handsfree: Vec<i32>,
    paused: bool,
    space_mute: bool,
}

impl Config {
    fn watches(&self, key: i32) -> bool {
        is_modifier(key) || matches!(key, vk::SPACE | vk::ESC)
            || self.handsfree.contains(&key)
            || self.holds.iter().any(|(_, keys)| keys.contains(&key))
            || self.taps.iter().any(|(_, keys)| keys.contains(&key))
    }
}

pub fn config(st: &Store) -> Config {
    let s = &st.settings;
    let mut holds = vec![(Hold::Dictate, ptt_keys(s))];
    for (h, k) in [
        (Hold::Command, &s.command_keys),
        (Hold::Ask, &s.ask_keys),
        (Hold::Cleanup, &s.cleanup_keys),
        (Hold::Scratch, &s.scratch_keys),
    ] {
        if !k.is_empty() {
            holds.push((h, k.clone()));
        }
    }
    let mut taps = vec![];
    for (e, k) in [
        (KeyEvent::PasteLast, &s.paste_last_keys),
        (KeyEvent::CopyLast, &s.copy_last_keys),
        (KeyEvent::PasteRaw, &s.paste_raw_keys),
        (KeyEvent::BeforeAfter, &s.before_after_keys),
        (KeyEvent::TogglePause, &s.pause_keys),
        (KeyEvent::NextLanguage, &s.language_keys),
        (KeyEvent::Bookmark, &s.bookmark_keys),
    ] {
        if !k.is_empty() {
            taps.push((e, k.clone()));
        }
    }
    // Each rewrite that has keys.
    for (i, t) in st.transforms.iter().enumerate() {
        if !t.keys.is_empty() {
            taps.push((KeyEvent::Transform(i), t.keys.clone()));
        }
    }
    Config { holds, taps, handsfree: s.handsfree_keys.clone(), paused: s.paused, space_mute: s.space_mute }
}

/// Set by the dictation engine: a recording is running, and whether it is hands-free.
static SESSION: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);

pub fn set_session(active: bool, locked: bool) {
    SESSION.store(active, Ordering::Relaxed);
    LOCKED.store(active && locked, Ordering::Relaxed);
}

/// A single state machine for hook notifications and polling. Remember physically
/// held chords even when an extra modifier disqualifies them. Releasing Alt after
/// Voice edit mustn't start dictation, but pressing Shift again with Win held should.
#[derive(Default)]
struct Listener {
    active: Option<(Hold, usize, Instant)>,
    held: Vec<bool>,
    taps: Vec<bool>,
    handsfree: bool,
    escape: bool,
    space: bool,
    chord_space: bool,
}

impl Listener {
    fn sample(&mut self, cfg: &Config, down: &dyn Fn(i32) -> bool, now: Instant, capture: bool, session: bool, locked: bool) -> Vec<KeyEvent> {
        let mut events = Vec::new();
        let enabled = !cfg.paused && !capture;
        self.held.resize(cfg.holds.len(), false);
        let mut best = None;
        for ((mode, keys), prev) in cfg.holds.iter().zip(&mut self.held) {
            let held = all_down(keys, down);
            if held && modifiers_match(keys, down) && keys.len() >= best.map_or(0, |(_, n, _)| n) {
                best = Some((*mode, keys.len(), !*prev));
            }
            *prev = held;
        }

        match (self.active, best.filter(|_| enabled)) {
            (None, Some((mode, len, true))) => {
                events.push(KeyEvent::Down(mode));
                self.active = Some((mode, len, now));
            }
            (Some((a, _, _)), Some((b, _, _))) if a == b => {}
            (Some((_, len, since)), Some((mode, n, true)))
                if n > len && now.duration_since(since) < Duration::from_millis(SWITCH_MS) =>
            {
                events.push(KeyEvent::Switch(mode));
                self.active = Some((mode, n, since));
            }
            (Some((mode, _, since)), _) => {
                events.push(KeyEvent::Up(mode, now.duration_since(since).as_millis() as u64));
                self.active = None;
            }
            _ => {}
        }

        let hf = chord_down_with(&cfg.handsfree, down);
        // Ctrl + Alt can itself be a hold preset. Adding Space still locks it.
        if hf && !self.handsfree && enabled {
            events.push(KeyEvent::HandsFree);
        }
        self.handsfree = hf;

        // Keep Space out of mute until it's released, even if Ctrl/Alt come up first.
        let space_key = down(vk::SPACE);
        self.chord_space = space_key && (hf || self.chord_space);
        let space = space_key && !self.chord_space && !capture && locked && cfg.space_mute;
        if session && locked && space != self.space {
            events.push(KeyEvent::Space(space));
        }
        self.space = space;

        let esc = down(vk::ESC);
        if session && esc && !self.escape {
            events.push(KeyEvent::Escape);
        }
        self.escape = esc;

        self.taps.resize(cfg.taps.len(), false);
        for ((ev, keys), prev) in cfg.taps.iter().zip(&mut self.taps) {
            let pressed = chord_down_with(keys, down);
            if pressed && !*prev && self.active.is_none() && !capture && (!cfg.paused || *ev == KeyEvent::TogglePause) {
                events.push(*ev);
            }
            *prev = pressed;
        }
        events
    }
}

/// The shortcut listener may run only once per program.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Where the listener sends key events; swapped when the dictation engine is restarted.
pub type Target<T> = Arc<Mutex<Sender<T>>>;

struct Input {
    cfg: Config,
    listener: Listener,
    // Suppressed keys have no OS-level down state until their release.
    taken: Vec<i32>,
    tx: Sender<(KeyEvent, bool)>,
}

impl Input {
    fn sample(&mut self, edge: Option<(i32, bool)>, read: &dyn Fn(i32) -> bool) -> bool {
        let Some((key, pressed)) = edge else { return self.dispatch(None, read) };
        if let Some(i) = self.taken.iter().position(|&k| k == key) {
            if !pressed {
                self.taken.swap_remove(i);
                self.dispatch(edge, read);
            }
            return true; // suppress repeats and release, even after a binding change
        }
        if !self.cfg.watches(key) {
            return false;
        }
        let take = self.dispatch(edge, read);
        if take {
            self.taken.push(key);
        }
        take
    }

    fn dispatch(&mut self, edge: Option<(i32, bool)>, read: &dyn Fn(i32) -> bool) -> bool {
        let pressed = edge.and_then(|(k, pressed)| pressed.then_some(k));
        let down = |k| key_state(k, edge, &|key| self.taken.contains(&key) || read(key));
        let capture = CAPTURES.load(Ordering::Relaxed) != 0;
        if capture && self.cfg.holds.iter().any(|(mode, keys)| *mode == Hold::Dictate && chord_down_with(keys, &down)) {
            TALK_DETECTED.store(true, Ordering::Relaxed);
        }
        let events = self.listener.sample(
            &self.cfg, &down, Instant::now(), capture, SESSION.load(Ordering::Relaxed), LOCKED.load(Ordering::Relaxed),
        );
        let mut take = pressed.is_some_and(|k| is_mouse(k) && !capture && !self.cfg.paused
            && self.cfg.holds.iter().any(|(_, keys)| keys.contains(&k) && chord_down_with(keys, &down)));
        for event in events {
            let mask = match event {
                KeyEvent::Down(mode) | KeyEvent::Switch(mode) => self.cfg.holds.iter().any(|(h, keys)| {
                    *h == mode && keys.iter().any(|&k| matches!(class_of(k), Some(Class::Win | Class::Alt)))
                }),
                KeyEvent::Up(..) => false,
                _ => {
                    // Suppress only the ordinary key that completed this shortcut.
                    if let Some(k) = pressed.filter(|&k| !is_modifier(k)) {
                        take |= match event {
                            KeyEvent::HandsFree => self.cfg.handsfree.contains(&k),
                            KeyEvent::Escape => k == vk::ESC,
                            KeyEvent::Space(_) => k == vk::SPACE,
                            _ => self.cfg.taps.iter().any(|(ev, keys)| *ev == event && keys.contains(&k)),
                        };
                    }
                    false
                }
            };
            let _ = self.tx.send((event, mask));
        }
        take
    }

    fn poll(&mut self, store: &Mutex<Store>, last_cfg: &mut Instant) {
        if last_cfg.elapsed() >= Duration::from_millis(300) {
            if let Ok(s) = store.try_lock() {
                self.cfg = config(&s);
                *last_cfg = Instant::now();
            }
        }
        self.sample(None, &key_down);
    }
}

pub fn spawn<T: Send + 'static>(store: Arc<Mutex<Store>>, target: Target<T>, wrap: fn(KeyEvent) -> T, wake: impl Fn() + Send + Sync + 'static) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let cfg = config(&store.lock().unwrap_or_else(|e| e.into_inner()));
    let (tx, rx) = std::sync::mpsc::channel();
    // Keep SendInput, engine locks and UI work off the hook thread. A single
    // consumer also preserves press/release order for very short taps.
    std::thread::spawn(move || {
        for (event, mask) in rx {
            if mask {
                mask_shortcut();
            }
            let target = target.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let _ = target.send(wrap(event));
            wake();
        }
    });
    std::thread::spawn(move || {
        let mut input = Input { cfg, listener: Listener::default(), taken: vec![], tx };
        let mut last_cfg = Instant::now();
        #[cfg(windows)]
        {
            input = hook::run(input, &store, &mut last_cfg);
        }
        // Also covers a Windows message loop that failed to start or exited.
        loop {
            std::thread::sleep(Duration::from_millis(POLL_MS));
            input.poll(&store, &mut last_cfg);
        }
    });
}

#[cfg(windows)]
mod hook;

// ---------------------------------------------------------------- recording a shortcut

/// Keys that can be read on this system while recording a new shortcut.
fn capture_candidates() -> Vec<i32> {
    let mut v: Vec<i32> = vec![vk::LSHIFT, vk::RSHIFT, vk::LCTRL, vk::RCTRL, vk::LALT, vk::RALT, vk::WIN, vk::RWIN, vk::SPACE, vk::ESC, vk::ENTER, vk::TAB];
    v.extend(0x30..=0x39);
    v.extend(0x41..=0x5A);
    v.extend(vk::F1..=vk::F12);
    if cfg!(windows) {
        v.extend([vk::XBUTTON1, vk::XBUTTON2, vk::MBUTTON, 0x2D, 0x2E, 0x21, 0x22, 0x23, 0x24]);
        v.extend([0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE]);
    }
    v
}

// "Record keys" and "Test shortcut" must never start the microphone or
// run a rewrite. A count handles replacing one capture with another.
static TALK_DETECTED: AtomicBool = AtomicBool::new(false);
static CAPTURES: AtomicUsize = AtomicUsize::new(0);

impl Drop for Capture {
    fn drop(&mut self) {
        CAPTURES.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Recording a shortcut in Settings: press the keys, let go, and the largest set held counts.
pub struct Capture {
    started: Instant,
    held: Vec<i32>,
    best: Vec<i32>,
}

impl Default for Capture {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture {
    pub fn new() -> Self {
        TALK_DETECTED.store(false, Ordering::Relaxed);
        CAPTURES.fetch_add(1, Ordering::Relaxed);
        Capture { started: Instant::now(), held: vec![], best: vec![] }
    }

    pub fn released(&self) -> bool {
        self.held.is_empty()
    }

    pub fn detected(&self) -> bool {
        TALK_DETECTED.load(Ordering::Relaxed)
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// The keys held right now (for showing while recording).
    pub fn held(&self) -> String {
        chord_name(&canonical(&self.held))
    }

    /// Call every frame; Some(keys) once every key has been let go after a press.
    pub fn tick(&mut self) -> Option<Vec<i32>> {
        let now: Vec<i32> = capture_candidates().into_iter().filter(|k| down(*k)).collect();
        if now.iter().any(|k| matches!(class_of(*k), Some(Class::Win | Class::Alt))) {
            mask_shortcut(); // don't open Start or the menu bar
        }
        if now.len() >= self.best.len() && !now.is_empty() {
            self.best = now.clone();
        }
        let done = now.is_empty() && !self.best.is_empty();
        self.held = now;
        done.then(|| canonical(&self.best))
    }
}

/// Left/right modifiers become "any Ctrl/Shift/Alt/Win", except a right-hand modifier on its own
/// (Right Alt, Right Ctrl, Right Shift are good single-key shortcuts).
fn canonical(keys: &[i32]) -> Vec<i32> {
    if keys.len() == 1 {
        return match keys[0] {
            vk::RWIN => vec![vk::WIN],
            vk::LSHIFT => vec![vk::SHIFT],
            vk::LCTRL => vec![vk::CTRL],
            vk::LALT => vec![vk::ALT],
            k => vec![k],
        };
    }
    let mut out: Vec<i32> = Vec::new();
    for &k in keys {
        let g = match class_of(k) {
            Some(Class::Shift) => vk::SHIFT,
            Some(Class::Ctrl) => vk::CTRL,
            Some(Class::Alt) => vk::ALT,
            Some(Class::Win) => vk::WIN,
            None => k,
        };
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

fn same_set(a: &[i32], b: &[i32]) -> bool {
    let mut x = canonical(a);
    let mut y = canonical(b);
    x.sort();
    y.sort();
    x == y
}

/// Can these keys be a shortcut? Duplicates and keys that would break typing or the system are
/// refused with a plain reason.
pub fn check_chord(keys: &[i32], others: &[(String, Vec<i32>)]) -> Result<(), String> {
    use vk::*;
    if keys.is_empty() {
        return Err("No keys were pressed.".into());
    }
    if let Some((name, _)) = others.iter().find(|(_, k)| !k.is_empty() && same_set(k, keys)) {
        return Err(format!("{} is already used for {name}.", chord_name(keys)));
    }
    let mods: Vec<Class> = keys.iter().filter_map(|k| class_of(*k)).collect();
    let main: Vec<i32> = keys.iter().copied().filter(|k| !is_modifier(*k)).collect();
    if keys.len() == 1 {
        let k = keys[0];
        let typing = matches!(k, 0x30..=0x39 | 0x41..=0x5A | SPACE | ENTER | TAB | BACK | ESC | DELETE | 0x25..=0x28 | 0xBA..=0xDE);
        if typing {
            return Err(format!("{} on its own is a typing key. Add Ctrl, Alt, Shift or {} to it.", key_name(k), key_name(WIN)));
        }
        if matches!(k, SHIFT | CTRL | ALT | WIN) {
            return Err(format!("{} on its own is used all the time. Use a right-hand key (Right Alt, Right Ctrl, Right Shift) or add another key.", key_name(k)));
        }
    }
    if mods.is_empty() && main.iter().any(|k| matches!(*k, 0x30..=0x39 | 0x41..=0x5A | SPACE | ENTER | TAB | BACK)) {
        return Err("Add Ctrl, Alt, Shift or Win: letters, numbers and Space alone would stop you typing them.".into());
    }
    let only = |m: &[Class], k: i32| mods.len() == m.len() && m.iter().all(|c| mods.contains(c)) && main == [k];
    let reserved: &[(&[Class], i32, &str)] = &[
        (&[Class::Win], 0x4C, "locks the computer"),
        (&[Class::Win], 0x44, "shows the desktop"),
        (&[Class::Win], 0x52, "opens Run"),
        (&[Class::Win], TAB, "opens Task View"),
        (&[Class::Alt], TAB, "switches windows"),
        (&[Class::Alt], 0x73, "closes the window"),
        (&[Class::Ctrl, Class::Alt], DELETE, "is reserved by the system"),
        (&[Class::Ctrl, Class::Shift], ESC, "opens Task Manager"),
        (&[Class::Ctrl], 0x43, "copies"),
        (&[Class::Ctrl], 0x56, "pastes"),
        (&[Class::Ctrl], 0x58, "cuts"),
        (&[Class::Ctrl], 0x5A, "undoes"),
        (&[Class::Ctrl], 0x41, "selects all"),
        (&[Class::Ctrl], 0x53, "saves"),
        (&[Class::Ctrl], 0x59, "redoes"),
    ];
    for (m, k, what) in reserved {
        if only(m, *k) {
            return Err(format!("{} {what}, so it can't be a QuietFlow shortcut.", chord_name(keys)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_are_named_and_checked() {
        assert_eq!(chord_name(&[vk::SHIFT, vk::WIN]), if cfg!(target_os = "macos") { "Cmd + Shift" } else if cfg!(target_os = "linux") { "Super + Shift" } else { "Win + Shift" });
        assert!(check_chord(&[0x41], &[]).is_err(), "a letter alone");
        assert!(check_chord(&[vk::CTRL], &[]).is_err(), "Ctrl alone");
        assert!(check_chord(&[vk::RALT], &[]).is_ok(), "Right Alt alone is fine");
        assert!(check_chord(&[vk::WIN, 0x4C], &[]).is_err(), "Win+L locks the PC");
        assert!(check_chord(&[vk::CTRL, 0x56], &[]).is_err(), "Ctrl+V pastes");
        assert!(check_chord(&[vk::SHIFT, vk::ALT, 0x31], &[]).is_ok());
        let others = vec![("Paste last".to_string(), vec![vk::SHIFT, vk::ALT, 0x56])];
        let e = check_chord(&[vk::ALT, vk::SHIFT, 0x56], &others).unwrap_err();
        assert!(e.contains("Paste last"), "{e}");
    }

    #[test]
    fn left_and_right_modifiers_become_one() {
        assert_eq!(canonical(&[vk::LALT, vk::RWIN]), vec![vk::ALT, vk::WIN]);
        assert_eq!(canonical(&[vk::RALT]), vec![vk::RALT]);
        assert_eq!(canonical(&[vk::LSHIFT]), vec![vk::SHIFT]);
    }

    #[test]
    fn presets_and_custom_keys() {
        let mut s = crate::store::Settings::default();
        assert_eq!(ptt_keys(&s), default_ptt_keys());
        assert_eq!(combos()[0].0, DEFAULT_COMBO, "the default preset is listed first");
        s.ptt_combo = CUSTOM_COMBO;
        s.ptt_keys = vec![vk::RSHIFT];
        assert_eq!(ptt_keys(&s), vec![vk::RSHIFT]);
    }

    fn windows_config() -> Config {
        use vk::*;
        Config {
            holds: vec![
                (Hold::Dictate, vec![WIN, SHIFT]),
                (Hold::Command, vec![WIN, SHIFT, ALT]),
                (Hold::Ask, vec![WIN, SHIFT, 0x41]),
            ],
            handsfree: vec![CTRL, ALT, SPACE],
            space_mute: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_second_press_can_keep_one_modifier_held() {
        use vk::*;
        let mut state = Listener::default();
        let cfg = windows_config();
        let start = Instant::now();
        let mut sample = |keys: &[i32], ms| {
            state.sample(&cfg, &|k| keys.contains(&k), start + Duration::from_millis(ms), false, false, false)
        };
        assert_eq!(sample(&[WIN, SHIFT], 0), [KeyEvent::Down(Hold::Dictate)]);
        assert!(sample(&[WIN, SHIFT], 90).is_empty());
        assert_eq!(sample(&[WIN], 110), [KeyEvent::Up(Hold::Dictate, 110)]);
        assert_eq!(sample(&[WIN, SHIFT], 180), [KeyEvent::Down(Hold::Dictate)]);
        assert_eq!(sample(&[SHIFT], 980), [KeyEvent::Up(Hold::Dictate, 800)]);
        assert_eq!(sample(&[WIN, SHIFT], 990), [KeyEvent::Down(Hold::Dictate)]);
    }

    #[test]
    fn releasing_a_longer_chord_does_not_restart_dictation() {
        use vk::*;
        for (extra, mode) in [(ALT, Hold::Command), (0x41, Hold::Ask)] {
            let cfg = windows_config();
            let mut state = Listener::default();
            let start = Instant::now();
            let mut sample = |keys: &[i32], ms| {
                state.sample(&cfg, &|k| keys.contains(&k), start + Duration::from_millis(ms), false, false, false)
            };
            assert_eq!(sample(&[SHIFT, WIN], 0), [KeyEvent::Down(Hold::Dictate)]);
            assert_eq!(sample(&[SHIFT, WIN, extra], 50), [KeyEvent::Switch(mode)]);
            assert_eq!(sample(&[SHIFT, WIN], 520), [KeyEvent::Up(mode, 520)]);
            assert!(sample(&[SHIFT, WIN], 550).is_empty());
            assert!(sample(&[], 600).is_empty());
        }
    }

    #[test]
    fn hook_and_polls_share_press_and_release_edges() {
        use vk::*;
        for (win, shift) in [(WIN, LSHIFT), (RWIN, RSHIFT)] {
            let (tx, rx) = std::sync::mpsc::channel();
            let mut input = Input { cfg: windows_config(), listener: Listener::default(), taken: vec![], tx };
            // During the callback the OS still reports the previous key state.
            input.sample(Some((shift, true)), &|k| k == win);
            input.sample(None, &|k| [win, SHIFT, shift].contains(&k));
            input.sample(Some((shift, false)), &|k| [win, SHIFT, shift].contains(&k));
            input.sample(None, &|k| k == win);
            assert_eq!(rx.try_recv().unwrap(), (KeyEvent::Down(Hold::Dictate), true));
            assert!(matches!(rx.try_recv(), Ok((KeyEvent::Up(Hold::Dictate, _), false))));
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn hands_free_handles_repeats_and_survives_a_missing_hook() {
        use vk::*;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut input = Input { cfg: windows_config(), listener: Listener::default(), taken: vec![], tx };
        let mods = |k| [CTRL, ALT].contains(&k);
        assert!(input.sample(Some((SPACE, true)), &mods));
        assert!(input.sample(Some((SPACE, true)), &mods));
        input.sample(None, &mods);
        assert!(input.sample(Some((SPACE, false)), &mods));
        assert_eq!(rx.try_recv().unwrap().0, KeyEvent::HandsFree);
        assert!(rx.try_recv().is_err());
        for _ in 0..3 {
            input.sample(None, &|k| mods(k) || k == SPACE);
        }
        assert_eq!(rx.try_recv().unwrap().0, KeyEvent::HandsFree);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn mouse_only_hands_free_consumes_both_edges_unless_paused() {
        let (tx, rx) = std::sync::mpsc::channel();
        let cfg = Config { handsfree: vec![vk::XBUTTON1], ..Default::default() };
        let mut input = Input { cfg, listener: Listener::default(), taken: vec![], tx };
        assert!(!input.sample(Some((vk::XBUTTON2, true)), &|_| false));
        assert!(input.sample(Some((vk::XBUTTON1, true)), &|_| false));
        input.cfg.paused = true;
        assert!(input.sample(Some((vk::XBUTTON1, false)), &|_| false));
        assert!(!input.sample(Some((vk::XBUTTON1, true)), &|_| false));
        assert_eq!(rx.try_recv().unwrap().0, KeyEvent::HandsFree);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn capture_and_pause_never_arm_a_held_key() {
        use vk::*;
        let mut cfg = windows_config();
        cfg.taps.push((KeyEvent::TogglePause, vec![F9]));
        let mut state = Listener::default();
        let keys = |k| [SHIFT, WIN].contains(&k);
        let now = Instant::now();
        assert!(state.sample(&cfg, &keys, now, true, false, false).is_empty());
        assert!(state.sample(&cfg, &keys, now, false, false, false).is_empty());
        cfg.paused = true;
        assert!(state.sample(&cfg, &|k| k == F9, now, true, false, false).is_empty());
        state.sample(&cfg, &|_| false, now, false, false, false);
        assert_eq!(state.sample(&cfg, &|k| k == F9, now, false, false, false), [KeyEvent::TogglePause]);
    }

    #[test]
    fn hands_free_space_does_not_mute_on_modifier_release() {
        use vk::*;
        let mut state = Listener::default();
        let mut sample = |keys: &[i32]| state.sample(&windows_config(), &|k| keys.contains(&k), Instant::now(), false, true, true);
        assert_eq!(sample(&[CTRL, ALT, SPACE]), [KeyEvent::HandsFree]);
        assert!(sample(&[SPACE]).is_empty());
        assert!(sample(&[]).is_empty());
        assert_eq!(sample(&[SPACE]), [KeyEvent::Space(true)]);
        assert_eq!(sample(&[]), [KeyEvent::Space(false)]);
        assert_eq!(sample(&[ESC]), [KeyEvent::Escape]);
        assert!(sample(&[ESC]).is_empty());
    }
}
