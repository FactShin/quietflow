//! Windows delivers low-level hooks to the thread that installed them. Run
//! polling on that same thread so a poll can't race an in-flight transition.
use super::*;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KillTimer, SetTimer, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_KEYDOWN, WM_KEYUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN,
    WM_XBUTTONUP,
};

thread_local! {
    static INPUT: RefCell<Option<Input>> = const { RefCell::new(None) };
}

pub(super) fn run(input: Input, store: &Mutex<Store>, last_cfg: &mut Instant) -> Input {
    unsafe {
        let timer = SetTimer(null_mut(), 0, POLL_MS as u32, None);
        if timer == 0 {
            crate::system::log("Couldn't start the shortcut timer. Using polling only.");
            return input;
        }
        INPUT.set(Some(input));
        let module = GetModuleHandleW(null());
        let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), module, 0);
        let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
        if kb.is_null() || ms.is_null() {
            crate::system::log(&format!(
                "Shortcut hooks available (keyboard {}, mouse {}). Polling is active.",
                !kb.is_null(), !ms.is_null()
            ));
        }
        let mut msg: MSG = std::mem::zeroed();
        let mut last_poll = Instant::now();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER && msg.wParam == timer {
                INPUT.with_borrow_mut(|slot| {
                    if let Some(input) = slot {
                        // A release may have happened while the PC was asleep.
                        if last_poll.elapsed() > Duration::from_secs(2) {
                            input.taken.clear();
                        }
                        last_poll = Instant::now();
                        input.poll(store, last_cfg);
                    }
                });
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        KillTimer(null_mut(), timer);
        for h in [kb, ms] {
            if !h.is_null() {
                UnhookWindowsHookEx(h);
            }
        }
        let mut input = INPUT.take().expect("shortcut listener");
        input.taken.clear();
        input
    }
}

fn transition(key: i32, pressed: bool) -> bool {
    INPUT.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else { return false };
        let Some(input) = slot.as_mut() else { return false };
        input.sample(Some((key, pressed)), &key_down)
    })
}

unsafe extern "system" fn kb_proc(code: i32, wparam: usize, lparam: isize) -> isize {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        if kb.dwExtraInfo != crate::winapi::INJECT_TAG {
            let w = wparam as u32;
            if matches!(w, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP)
                && transition(kb.vkCode as i32, matches!(w, WM_KEYDOWN | WM_SYSKEYDOWN))
            {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: usize, lparam: isize) -> isize {
    if code == HC_ACTION as i32 {
        let w = wparam as u32;
        let key = match w {
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let m = &*(lparam as *const MSLLHOOKSTRUCT);
                Some(if m.mouseData >> 16 == 1 { vk::XBUTTON1 } else { vk::XBUTTON2 })
            }
            WM_MBUTTONDOWN | WM_MBUTTONUP => Some(vk::MBUTTON),
            _ => None,
        };
        if key.is_some_and(|k| transition(k, matches!(w, WM_XBUTTONDOWN | WM_MBUTTONDOWN))) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}
