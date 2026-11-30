//! Global shortcuts.
//!
//! Hold shortcuts (dictate, Voice edit, Ask, dictate-with-cleanup, Notepad) are read by
//! polling the keyboard. Hands-free has its own shortcut: one press starts listening, the next
//! press stops. On Windows a low-level keyboard hook also takes the tap shortcuts that include a
//! letter, number or function key (so the key isn't typed into the app as well), Esc only while
//! something is recording, Space while muting in hands-free, and mouse side buttons used as
//! shortcuts.
//!
//! The defaults are in `store::Settings::default` and `DEFAULT_COMBO` below.

use crate::store::Store;
use crate::winapi::{key_down, mask_shortcut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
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

/// Mouse side buttons taken by the Windows mouse hook (their state isn't visible otherwise).
static XB_DOWN: [AtomicBool; 3] = [AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false)];
static MOUSE_HOOK: AtomicBool = AtomicBool::new(false);

fn down(k: i32) -> bool {
    if MOUSE_HOOK.load(Ordering::Relaxed) && is_mouse(k) {
        return XB_DOWN[(k - vk::MBUTTON) as usize].load(Ordering::Relaxed);
    }
    match k {
        vk::WIN => key_down(vk::WIN) || key_down(vk::RWIN),
        other => key_down(other),
    }
}

fn class_down(c: Class) -> bool {
    match c {
        Class::Shift => key_down(vk::SHIFT),
        Class::Ctrl => key_down(vk::CTRL),
        Class::Alt => key_down(vk::ALT),
        Class::Win => key_down(vk::WIN) || key_down(vk::RWIN),
    }
}

/// All keys of the chord are down and no other modifier is (AltGr counts as Ctrl too).
fn chord_down_with(keys: &[i32], is_down: &dyn Fn(i32) -> bool) -> bool {
    if keys.is_empty() || !keys.iter().all(|k| is_down(*k)) {
        return false;
    }
    let used: Vec<Class> = keys.iter().filter_map(|k| class_of(*k)).collect();
    for c in [Class::Shift, Class::Ctrl, Class::Alt, Class::Win] {
        if class_down(c) && !used.contains(&c) {
            if c == Class::Ctrl && keys.contains(&vk::RALT) {
                continue;
            }
            return false;
        }
    }
    true
}

fn chord_down(keys: &[i32]) -> bool {
    chord_down_with(keys, &down)
}

fn any_down(keys: &[i32]) -> bool {
    keys.iter().any(|k| down(*k))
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
static CONFIG: RwLock<Option<Config>> = RwLock::new(None);
/// True once the Windows keyboard hook is in place (it then takes Esc, Space and key shortcuts).
static KEY_HOOK: AtomicBool = AtomicBool::new(false);

pub fn set_session(active: bool, locked: bool) {
    SESSION.store(active, Ordering::Relaxed);
    LOCKED.store(active && locked, Ordering::Relaxed);
}

/// Shortcuts with a letter, number or other ordinary key are taken by the hook on Windows.
fn hooked(keys: &[i32]) -> bool {
    KEY_HOOK.load(Ordering::Relaxed) && keys.iter().any(|k| !is_modifier(*k) && !is_mouse(*k))
}

/// The shortcut listener may run only once per program, so two listeners
/// never fight over the keys.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Where the listener sends key events; swapped when the dictation engine is restarted.
pub type Target<T> = Arc<Mutex<Sender<T>>>;

pub fn spawn<T: Send + 'static>(store: Arc<Mutex<Store>>, target: Target<T>, wrap: fn(KeyEvent) -> T, wake: impl Fn() + Send + Sync + 'static) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Ok(s) = store.lock() {
        *CONFIG.write().unwrap() = Some(config(&s));
    }
    let wake = Arc::new(wake);
    let send: Arc<dyn Fn(KeyEvent) + Send + Sync> = {
        let (target, wake) = (target.clone(), wake.clone());
        Arc::new(move |e: KeyEvent| {
            let tx = target.lock().unwrap().clone();
            // If the engine is gone, keep listening: the window restarts the engine.
            let _ = tx.send(wrap(e));
            wake();
        })
    };
    #[cfg(windows)]
    hook::install(send.clone());
    std::thread::spawn(move || {
        let mut active: Option<(Hold, Vec<i32>, Instant)> = None;
        let mut rearm: Option<Vec<i32>> = None;
        let mut prev_taps: Vec<bool> = Vec::new();
        let mut prev_space = false;
        let mut chord_space = false;
        let mut prev_esc = false;
        let mut prev_hf = false;
        let mut last_cfg = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(POLL_MS));
            // Settings changes apply without a restart.
            if last_cfg.elapsed() > Duration::from_millis(300) {
                last_cfg = Instant::now();
                if let Ok(s) = store.try_lock() {
                    *CONFIG.write().unwrap() = Some(config(&s));
                }
            }
            let cfg = CONFIG.read().unwrap().clone().unwrap_or_default();
            let mut events = Vec::new();

            // Hold shortcuts: the most specific chord that is down.
            if let Some(r) = &rearm {
                if !any_down(r) {
                    rearm = None;
                }
            }
            let best = if cfg.paused {
                None
            } else {
                cfg.holds.iter().filter(|(_, k)| chord_down(k)).max_by_key(|(_, k)| k.len()).cloned()
            };
            match (&active, best) {
                (None, Some((h, keys))) if rearm.is_none() => {
                    if keys.iter().any(|k| matches!(class_of(*k), Some(Class::Win | Class::Alt))) {
                        mask_shortcut();
                    }
                    events.push(KeyEvent::Down(h));
                    active = Some((h, keys, Instant::now()));
                }
                (Some((a, akeys, since)), Some((b, bkeys))) if *a != b => {
                    if since.elapsed() < Duration::from_millis(SWITCH_MS) && bkeys.len() > akeys.len() {
                        if bkeys.iter().any(|k| matches!(class_of(*k), Some(Class::Win | Class::Alt))) {
                            mask_shortcut();
                        }
                        events.push(KeyEvent::Switch(b));
                        active = Some((b, bkeys, *since));
                    } else {
                        events.push(KeyEvent::Up(*a, since.elapsed().as_millis() as u64));
                        rearm = Some(akeys.clone());
                        active = None;
                    }
                }
                (Some((a, akeys, since)), None) => {
                    events.push(KeyEvent::Up(*a, since.elapsed().as_millis() as u64));
                    rearm = Some(akeys.clone());
                    active = None;
                }
                _ => {}
            }

            // The hands-free shortcut: one press starts listening, the next press stops.
            let hf_down = !cfg.handsfree.is_empty() && chord_down(&cfg.handsfree);
            let hf = !cfg.paused && active.is_none() && !hooked(&cfg.handsfree) && hf_down;
            if hf && !prev_hf {
                events.push(KeyEvent::HandsFree);
            }
            prev_hf = hf;

            // Space while hands-free: mute (unless the hook does it). A Space press that belongs to
            // the hands-free shortcut is not a mute, for as long as Space stays down.
            let space_key = key_down(vk::SPACE);
            if !space_key {
                chord_space = false;
            } else if hf_down {
                chord_space = true;
            }
            let space = space_key && !chord_space;
            if active.is_none() && SESSION.load(Ordering::Relaxed) && LOCKED.load(Ordering::Relaxed)
                && cfg.space_mute && !KEY_HOOK.load(Ordering::Relaxed) && space != prev_space
            {
                events.push(KeyEvent::Space(space));
            }
            prev_space = space;

            // Esc (the hook takes it on Windows, only while recording).
            let esc = key_down(vk::ESC);
            if esc && !prev_esc && !KEY_HOOK.load(Ordering::Relaxed) {
                events.push(KeyEvent::Escape);
            }
            prev_esc = esc;

            // Tap shortcuts (rising edge), when not held as part of a hold shortcut.
            prev_taps.resize(cfg.taps.len(), false);
            for (i, (ev, keys)) in cfg.taps.iter().enumerate() {
                if hooked(keys) {
                    prev_taps[i] = false;
                    continue;
                }
                let now = chord_down(keys);
                let allowed = !cfg.paused || *ev == KeyEvent::TogglePause;
                if now && !prev_taps[i] && active.is_none() && allowed {
                    events.push(*ev);
                }
                prev_taps[i] = now;
            }

            for e in events {
                send(e);
            }
        }
    });
}

/// Windows: the low-level keyboard and mouse hooks.
#[cfg(windows)]
mod hook {
    use super::*;
    use std::collections::HashSet;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, HC_ACTION, KBDLLHOOKSTRUCT, MSG,
        MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_SYSKEYDOWN,
        WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    static SEND: Mutex<Option<Arc<dyn Fn(KeyEvent) + Send + Sync>>> = Mutex::new(None);
    /// Keys whose press was taken, so their release is taken too.
    static TAKEN: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

    fn emit(e: KeyEvent) {
        if let Some(f) = SEND.lock().ok().and_then(|s| s.clone()) {
            // Never block the hook: hand the event to a short-lived thread.
            std::thread::spawn(move || f(e));
        }
    }

    fn taken(op: impl FnOnce(&mut HashSet<u32>) -> bool) -> bool {
        TAKEN.lock().map(|mut t| op(t.get_or_insert_with(HashSet::new))).unwrap_or(false)
    }

    pub fn install(send: Arc<dyn Fn(KeyEvent) + Send + Sync>) {
        *SEND.lock().unwrap() = Some(send);
        std::thread::spawn(|| unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hinst, 0);
            KEY_HOOK.store(!kb.is_null(), Ordering::Relaxed);
            let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
            MOUSE_HOOK.store(!ms.is_null(), Ordering::Relaxed);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }

    unsafe extern "system" fn kb_proc(code: i32, wparam: usize, lparam: isize) -> isize {
        if code == HC_ACTION as i32 {
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            // Our own typed keys (Ctrl+V, typing the text) pass straight through.
            if kb.dwExtraInfo != crate::winapi::INJECT_TAG {
                let vkc = kb.vkCode;
                let is_down = wparam == WM_KEYDOWN as usize || wparam == WM_SYSKEYDOWN as usize;
                let is_up = wparam == WM_KEYUP as usize || wparam == WM_SYSKEYUP as usize;
                if is_up && taken(|t| t.remove(&vkc)) {
                    if vkc as i32 == vk::SPACE {
                        emit(KeyEvent::Space(false));
                    }
                    return 1;
                }
                if is_down {
                    if taken(|t| t.contains(&vkc)) {
                        return 1; // key repeat of a taken key
                    }
                    if decide(vkc as i32) {
                        taken(|t| t.insert(vkc));
                        return 1;
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    /// Should this key press be taken (and which event does it make)?
    fn decide(k: i32) -> bool {
        let cfg = CONFIG.read().ok().and_then(|c| c.clone()).unwrap_or_default();
        let session = SESSION.load(Ordering::Relaxed);
        if k == vk::ESC && session {
            emit(KeyEvent::Escape);
            return true;
        }
        // The key being pressed now isn't "down" yet for GetAsyncKeyState: count it as down.
        let is_down = |x: i32| x == k || super::down(x);
        let hands_free = !cfg.paused && !cfg.handsfree.is_empty() && cfg.handsfree.contains(&k) && chord_down_with(&cfg.handsfree, &is_down);
        // Space alone mutes while hands-free; Space as part of the hands-free shortcut stops it (below).
        if k == vk::SPACE && session && LOCKED.load(Ordering::Relaxed) && cfg.space_mute && !hands_free {
            emit(KeyEvent::Space(true));
            return true;
        }
        if is_modifier(k) {
            return false;
        }
        for (ev, keys) in &cfg.taps {
            if keys.contains(&k) && chord_down_with(keys, &is_down) && (!cfg.paused || *ev == KeyEvent::TogglePause) {
                emit(*ev);
                return true;
            }
        }
        if hands_free {
            emit(KeyEvent::HandsFree);
            return true;
        }
        false
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: usize, lparam: isize) -> isize {
        if code == HC_ACTION as i32 {
            let m = &*(lparam as *const MSLLHOOKSTRUCT);
            let w = wparam as u32;
            let button = match w {
                WM_XBUTTONDOWN | WM_XBUTTONUP => {
                    if (m.mouseData >> 16) & 0xFFFF == 1 {
                        Some(vk::XBUTTON1)
                    } else {
                        Some(vk::XBUTTON2)
                    }
                }
                WM_MBUTTONDOWN | WM_MBUTTONUP => Some(vk::MBUTTON),
                _ => None,
            };
            if let Some(b) = button {
                let cfg = CONFIG.read().ok().and_then(|c| c.clone()).unwrap_or_default();
                let used = cfg.holds.iter().any(|(_, k)| k.contains(&b)) || cfg.taps.iter().any(|(_, k)| k.contains(&b));
                if used {
                    let pressed = matches!(w, WM_XBUTTONDOWN | WM_MBUTTONDOWN);
                    XB_DOWN[(b - vk::MBUTTON) as usize].store(pressed, Ordering::Relaxed);
                    return 1; // the browser doesn't also go back
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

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
        Capture { started: Instant::now(), held: vec![], best: vec![] }
    }

    /// The keys held right now (for showing while recording).
    pub fn held(&self) -> String {
        chord_name(&canonical(&self.held))
    }

    /// Call every frame; Some(keys) once every key has been let go after a press.
    pub fn tick(&mut self) -> Option<Vec<i32>> {
        if self.started.elapsed() < Duration::from_millis(250) {
            return None; // ignore the click on the "Record keys" button
        }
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
}
