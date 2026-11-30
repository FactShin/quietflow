//! Small Windows helpers: key state, synthetic key presses, the active window.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND};
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL,
        TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        AttachThreadInput, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, OpenProcessToken,
        QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP,
    };
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetAncestor, GetForegroundWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE,
    };

    pub fn key_down(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    /// A program's integrity level (Windows' measure of how many rights it runs with), or the
    /// error code when it can't be read.
    unsafe fn integrity_level(process: HANDLE) -> Result<u32, u32> {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(GetLastError());
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenIntegrityLevel, std::ptr::null_mut(), 0, &mut len);
        // u64 storage keeps the label structure aligned.
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let ok = GetTokenInformation(token, TokenIntegrityLevel, buf.as_mut_ptr().cast(), len, &mut len);
        let err = GetLastError();
        CloseHandle(token);
        if ok == 0 {
            return Err(err);
        }
        let label = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        let sid = label.Label.Sid;
        let parts = *GetSidSubAuthorityCount(sid);
        if parts == 0 {
            return Err(0);
        }
        Ok(*GetSidSubAuthority(sid, u32::from(parts) - 1))
    }

    /// Would Windows drop key presses sent to this window? It does when the window's program runs
    /// with more rights than QuietFlow (for example "as administrator"), so the two programs'
    /// integrity levels are compared. A program whose level may not even be read counts as higher.
    pub fn paste_blocked_by_uipi(h: isize) -> bool {
        unsafe {
            let hwnd = if h == 0 { GetForegroundWindow() } else { h as HWND };
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 || pid == GetCurrentProcessId() {
                return false;
            }
            let Ok(ours) = integrity_level(GetCurrentProcess()) else { return false };
            let hp = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if hp.is_null() {
                return false; // can't tell: try the paste
            }
            let theirs = integrity_level(hp);
            CloseHandle(hp);
            match theirs {
                Ok(level) => level > ours,
                Err(code) => code == ERROR_ACCESS_DENIED,
            }
        }
    }

    /// QuietFlow's own integrity level can be read (used by the paste check above).
    #[cfg(test)]
    pub fn own_integrity_level() -> Option<u32> {
        unsafe { integrity_level(GetCurrentProcess()).ok() }
    }

    /// Free space on the drive holding `path` (it may not exist yet: its nearest existing parent
    /// is asked), in bytes.
    pub fn free_bytes(path: &std::path::Path) -> Option<u64> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let mut p = path;
        while !p.exists() {
            p = p.parent()?;
        }
        let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut free: u64 = 0;
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }

    /// Put plain text (CF_UNICODETEXT = 13) and, if given, an "HTML Format" copy on the clipboard
    /// together, retrying the open while another program holds the clipboard.
    pub fn set_clipboard(text: &str, html_fragment: Option<&str>) -> bool {
        let cf = html_fragment.map(crate::richtext::cf_html);
        let html: Option<&[u8]> = cf.as_deref();
        use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, RegisterClipboardFormatW};
        unsafe {
            if !open_clipboard(std::ptr::null_mut()) {
                return false;
            }
            EmptyClipboard();
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let wide_bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let mut ok = put_clipboard(13, wide_bytes);
            if let Some(h) = html {
                let name: Vec<u16> = "HTML Format".encode_utf16().chain(std::iter::once(0)).collect();
                let fmt = RegisterClipboardFormatW(name.as_ptr());
                let mut v = h.to_vec();
                v.push(0);
                ok &= fmt != 0 && put_clipboard(fmt, &v);
            }
            CloseClipboard();
            ok
        }
    }

    unsafe fn put_clipboard(format: u32, bytes: &[u8]) -> bool {
        use windows_sys::Win32::Foundation::GlobalFree;
        use windows_sys::Win32::System::DataExchange::SetClipboardData;
        use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(h);
        if SetClipboardData(format, h).is_null() {
            GlobalFree(h);
            return false;
        }
        true
    }

    /// Close any other running QuietFlow (an older version left open would otherwise keep
    /// answering the shortcut) by asking its window to close, then waiting up to 3 seconds.
    /// It never force-stops another program.
    pub fn close_other_instances() -> usize {
        use windows_sys::Win32::Foundation::{BOOL, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindow, PostMessageW, WM_CLOSE};
        unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let list = &mut *(lparam as *mut Vec<isize>);
            list.push(hwnd as isize);
            1
        }
        let me = std::process::id();
        let mut all: Vec<isize> = Vec::new();
        unsafe {
            EnumWindows(Some(collect), &mut all as *mut Vec<isize> as LPARAM);
        }
        let mut asked: Vec<isize> = Vec::new();
        for h in all {
            let (exe, title) = window_info(h);
            if title != "QuietFlow" || !exe.to_lowercase().starts_with("quietflow") {
                continue;
            }
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(h as HWND, &mut pid);
            }
            if pid == 0 || pid == me {
                continue;
            }
            unsafe {
                PostMessageW(h as HWND, WM_CLOSE, 0, 0);
            }
            asked.push(h);
        }
        // Wait (up to 3 s) for those windows to go away.
        let t0 = std::time::Instant::now();
        while asked.iter().any(|h| unsafe { IsWindow(*h as HWND) } != 0)
            && t0.elapsed() < std::time::Duration::from_secs(3)
        {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        asked.len()
    }

    /// Changes whenever anything is copied (reading does not change it).
    pub fn clipboard_seq() -> u32 {
        unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
    }

    /// A top-level window by its exact title (0 if none).
    pub fn find_window(title: &str) -> isize {
        let w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { FindWindowW(std::ptr::null(), w.as_ptr()) as isize }
    }

    /// Clip a window to a rounded rectangle (so nothing shows around the floating bar) and make it
    /// a tool window that never takes focus when clicked, so typing stays in the person's app.
    pub fn shape_window(h: isize, l: i32, t: i32, r: i32, b: i32, radius: i32) {
        if h == 0 {
            return;
        }
        unsafe {
            let hwnd = h as HWND;
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let want = ex | super::WS_EX_NOACTIVATE | super::WS_EX_TOOLWINDOW;
            if want != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            }
            let rgn = CreateRoundRectRgn(l, t, r + 1, b + 1, radius, radius);
            SetWindowRgn(hwnd, rgn, 1);
        }
    }

    /// One SendInput batch. Every event carries our tag in dwExtraInfo, and Insert is sent as an
    /// extended key.
    pub fn send_keys(seq: &[(u16, bool)]) -> bool {
        let inputs: Vec<INPUT> = seq
            .iter()
            .map(|&(vk, up)| {
                let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
                if vk == super::VK_INSERT {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: 0,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: super::INJECT_TAG,
                        },
                    },
                }
            })
            .collect();
        let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
        sent as usize == inputs.len()
    }

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    /// (program file name, window title) of a window.
    pub fn window_info(h: isize) -> (String, String) {
        unsafe {
            let hwnd = h as HWND;
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let mut exe = String::new();
            let hp = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !hp.is_null() {
                let mut pbuf = [0u16; 1024];
                let mut size = pbuf.len() as u32;
                if QueryFullProcessImageNameW(hp, 0, pbuf.as_mut_ptr(), &mut size) != 0 {
                    let path = String::from_utf16_lossy(&pbuf[..size as usize]);
                    exe = path.rsplit(['\\', '/']).next().unwrap_or("").to_string();
                }
                CloseHandle(hp);
            }
            (exe, title)
        }
    }

    /// Is this window in front, either itself or as the top-level window of the one in front?
    fn is_foreground(hwnd: HWND) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            fg == hwnd || GetAncestor(fg, super::GA_ROOT) == hwnd
        }
    }

    /// Bring a window back to the front so the paste lands there: un-minimise it if needed, ask
    /// Windows to put it in front, then check a few times. Returns whether it got focus.
    pub fn focus(h: isize) -> bool {
        if h == 0 {
            return false;
        }
        let hwnd = h as HWND;
        unsafe {
            let minimised = IsIconic(hwnd) != 0;
            if !minimised && is_foreground(hwnd) {
                return true;
            }
            if minimised {
                ShowWindow(hwnd, super::SW_RESTORE);
                std::thread::sleep(std::time::Duration::from_millis(super::RESTORE_WAIT_MS));
            }
            // Join the input of the window in front first, so Windows lets a background program
            // switch focus.
            let fg = GetForegroundWindow();
            let fg_thread = GetWindowThreadProcessId(fg, std::ptr::null_mut());
            let me = GetCurrentThreadId();
            AttachThreadInput(me, fg_thread, 1);
            SetForegroundWindow(hwnd);
            AttachThreadInput(me, fg_thread, 0);
        }
        for attempt in 0..super::FOCUS_TRIES {
            if is_foreground(hwnd) {
                return true;
            }
            if attempt + 1 < super::FOCUS_TRIES {
                std::thread::sleep(std::time::Duration::from_millis(super::FOCUS_CHECK_MS));
            }
        }
        false
    }

    // ------------------------------------------------------------ clipboard, kept whole

    /// Open the clipboard. Another program may be holding it for a moment, so try a few times.
    unsafe fn open_clipboard(owner: HWND) -> bool {
        use windows_sys::Win32::System::DataExchange::OpenClipboard;
        for attempt in 0..super::CLIPBOARD_TRIES {
            if OpenClipboard(owner) != 0 {
                return true;
            }
            if attempt + 1 < super::CLIPBOARD_TRIES {
                std::thread::sleep(std::time::Duration::from_millis(super::CLIPBOARD_RETRY_MS));
            }
        }
        false
    }

    /// Everything on the clipboard (text, pictures, copied files…), so it can be put back exactly.
    #[derive(Default, Clone)]
    pub struct SavedClip {
        formats: Vec<(u32, Vec<u8>)>,
    }

    impl SavedClip {
        pub fn is_empty(&self) -> bool {
            self.formats.is_empty()
        }
    }

    /// Copy every clipboard format that is plain memory (text, HTML, RTF, pictures as DIB, file
    /// lists…), up to 64 MB. `rich` = false keeps only text.
    pub fn clipboard_save(rich: bool) -> SavedClip {
        use windows_sys::Win32::System::DataExchange::{CloseClipboard, EnumClipboardFormats, GetClipboardData};
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        let mut out = SavedClip::default();
        unsafe {
            if !open_clipboard(std::ptr::null_mut()) {
                return out;
            }
            let mut fmt = 0u32;
            let mut total = 0usize;
            loop {
                fmt = EnumClipboardFormats(fmt);
                if fmt == 0 {
                    break;
                }
                if !rich && fmt != 13 {
                    continue;
                }
                // Formats held as drawing objects (bitmap, metafile, palette, owner-drawn) can't be
                // copied as memory; their memory twins (DIB, …) are kept instead.
                if matches!(fmt, 2 | 3 | 9 | 14 | 0x80..=0x8E) {
                    continue;
                }
                let h = GetClipboardData(fmt);
                if h.is_null() {
                    continue;
                }
                let size = GlobalSize(h as _);
                if size == 0 || total + size > 64 * 1_048_576 {
                    continue;
                }
                let p = GlobalLock(h as _) as *const u8;
                if p.is_null() {
                    continue;
                }
                out.formats.push((fmt, std::slice::from_raw_parts(p, size).to_vec()));
                GlobalUnlock(h as _);
                total += size;
            }
            CloseClipboard();
        }
        out
    }

    pub fn clipboard_restore(s: &SavedClip) -> bool {
        use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard};
        if s.formats.is_empty() {
            return false;
        }
        unsafe {
            if !open_clipboard(std::ptr::null_mut()) {
                return false;
            }
            EmptyClipboard();
            let mut ok = true;
            for (fmt, bytes) in &s.formats {
                ok &= put_clipboard(*fmt, bytes);
            }
            CloseClipboard();
            ok
        }
    }

    // ------------------------------------------------------------ typing, copying, window facts

    /// Type text key by key (for apps that don't take pastes). Line breaks are Enter, or
    /// Shift+Enter in chat apps where Enter would send.
    pub fn type_text(text: &str, newline_shift: bool) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_UNICODE;
        let mut ok = true;
        let mut batch: Vec<INPUT> = Vec::new();
        let flush = |batch: &mut Vec<INPUT>, ok: &mut bool| {
            if batch.is_empty() {
                return;
            }
            let sent = unsafe { SendInput(batch.len() as u32, batch.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
            *ok &= sent as usize == batch.len();
            batch.clear();
            std::thread::sleep(std::time::Duration::from_millis(8));
        };
        let key = |vk: u16, scan: u16, flags: u32| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: super::INJECT_TAG } },
        };
        for ch in text.replace("\r\n", "\n").chars() {
            match ch {
                '\n' => {
                    flush(&mut batch, &mut ok);
                    if newline_shift {
                        ok &= super::press_combo(&[super::VK_SHIFT as u16, 0x0D]);
                    } else {
                        ok &= super::press_combo(&[0x0D]);
                    }
                }
                '\t' => {
                    flush(&mut batch, &mut ok);
                    ok &= super::press_combo(&[0x09]);
                }
                c => {
                    let mut buf = [0u16; 2];
                    for u in c.encode_utf16(&mut buf) {
                        batch.push(key(0, *u, KEYEVENTF_UNICODE));
                        batch.push(key(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                    }
                    if batch.len() >= 64 {
                        flush(&mut batch, &mut ok);
                    }
                }
            }
        }
        flush(&mut batch, &mut ok);
        ok
    }

    /// Let go of any Win or Alt key the person still holds. The releases go out in one batch with
    /// the masking key pressed around them, so Windows opens neither Start nor a menu.
    pub fn release_win_alt() {
        let held: Vec<u16> = [super::VK_LWIN, super::VK_RWIN, super::VK_LMENU, super::VK_RMENU]
            .iter()
            .filter(|k| key_down(**k))
            .map(|k| *k as u16)
            .collect();
        if held.is_empty() {
            return;
        }
        let mut seq = vec![(super::VK_MASK, false)];
        seq.extend(held.iter().map(|k| (*k, true)));
        seq.push((super::VK_MASK, true));
        send_keys(&seq);
    }

    /// Before a copy or paste shortcut is sent: let go of Win/Alt and give Shift a moment to come up.
    pub fn release_held_modifiers() {
        release_win_alt();
        let t0 = std::time::Instant::now();
        while key_down(super::VK_SHIFT) && t0.elapsed() < std::time::Duration::from_millis(800) {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }

    /// The text selected in the app in front (Ctrl+C), with the clipboard put back afterwards.
    pub fn copy_selection() -> Option<String> {
        let saved = clipboard_save(true);
        let seq0 = clipboard_seq();
        release_held_modifiers();
        super::press_combo(&[super::VK_CONTROL as u16, 0x43]);
        let t0 = std::time::Instant::now();
        while clipboard_seq() == seq0 && t0.elapsed() < std::time::Duration::from_millis(500) {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if clipboard_seq() == seq0 {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        let text = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok());
        if !saved.is_empty() {
            clipboard_restore(&saved);
        }
        text.filter(|t| !t.trim().is_empty())
    }

    /// The desktop or taskbar (no text box to type into).
    pub fn is_desktop(h: isize) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;
        if h == 0 {
            return true;
        }
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(h as HWND, buf.as_mut_ptr(), buf.len() as i32) };
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }

    /// Titles of the visible windows (call detection).
    pub fn window_titles() -> Vec<String> {
        use windows_sys::Win32::Foundation::{BOOL, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible};
        unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if IsWindowVisible(hwnd) != 0 {
                let list = &mut *(lparam as *mut Vec<isize>);
                list.push(hwnd as isize);
            }
            1
        }
        let mut all: Vec<isize> = Vec::new();
        unsafe {
            EnumWindows(Some(collect), &mut all as *mut Vec<isize> as LPARAM);
        }
        all.into_iter().map(|h| window_info(h).1).filter(|t| !t.is_empty()).collect()
    }
}

/// macOS and Linux: keys are read with device_query (macOS) or straight from the X server (Linux),
/// pasting uses enigo, the clipboard (with an HTML copy for lists) uses arboard. Window handling
/// that only Windows has is skipped.
#[cfg(not(windows))]
mod imp {
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    thread_local! {
        static CACHE: RefCell<(Option<Instant>, Vec<String>)> = const { RefCell::new((None, Vec::new())) };
    }

    /// Names of the keys held right now (cached for 5 ms so one poll reads the keyboard once).
    fn held() -> Vec<String> {
        let fresh = CACHE.with(|c| c.borrow().0.map(|t| t.elapsed() < Duration::from_millis(5)).unwrap_or(false));
        if fresh {
            return CACHE.with(|c| c.borrow().1.clone());
        }
        let keys = read_keys();
        CACHE.with(|c| *c.borrow_mut() = (Some(Instant::now()), keys.clone()));
        keys
    }

    /// macOS: device_query (needs Accessibility / Input Monitoring permission).
    #[cfg(target_os = "macos")]
    fn read_keys() -> Vec<String> {
        use device_query::DeviceQuery;
        thread_local! {
            static DEVICE: RefCell<Option<Option<device_query::DeviceState>>> = const { RefCell::new(None) };
        }
        DEVICE.with(|d| {
            let mut d = d.borrow_mut();
            if d.is_none() {
                // Without Accessibility / Input Monitoring permission this can fail.
                *d = Some(std::panic::catch_unwind(device_query::DeviceState::new).ok());
            }
            match d.as_ref().and_then(|x| x.as_ref()) {
                Some(state) => state.get_keys().iter().map(|k| format!("{k:?}")).collect(),
                None => Vec::new(),
            }
        })
    }

    /// Linux: asks the X server which keys are down (QueryKeymap) and names them from the
    /// keyboard map, in pure Rust (x11rb), so the program needs no X11 C libraries to start and the
    /// same build runs on any distribution. Works on X11 desktops (and for X11 apps under XWayland).
    #[cfg(not(target_os = "macos"))]
    fn read_keys() -> Vec<String> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::ConnectionExt;
        struct Kb {
            conn: x11rb::rust_connection::RustConnection,
            syms: Vec<Vec<u32>>,
            min: u8,
        }
        fn open() -> Option<Kb> {
            let (conn, _) = x11rb::connect(None).ok()?;
            let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
            let map = conn.get_keyboard_mapping(min, max - min + 1).ok()?.reply().ok()?;
            let per = (map.keysyms_per_keycode as usize).max(1);
            let syms = map.keysyms.chunks(per).map(|c| c.to_vec()).collect();
            Some(Kb { conn, syms, min })
        }
        fn name(sym: u32) -> Option<String> {
            Some(match sym {
                0xffe3 => "LControl".into(),
                0xffe4 => "RControl".into(),
                0xffe1 => "LShift".into(),
                0xffe2 => "RShift".into(),
                0xffe9 => "LAlt".into(),
                0xffea | 0xfe03 => "RAlt".into(), // Alt_R, or AltGr (ISO_Level3_Shift) on many layouts
                0xffeb | 0xffe7 => "LMeta".into(), // Super_L / Meta_L
                0xffec | 0xffe8 => "RMeta".into(),
                0x20 => "Space".into(),
                0xff1b => "Escape".into(),
                0xffe5 => "CapsLock".into(),
                0xff0d => "Enter".into(),
                0xff09 => "Tab".into(),
                0xffbe..=0xffc9 => format!("F{}", sym - 0xffbe + 1),
                0x30..=0x39 => format!("Key{}", sym - 0x30),
                0x61..=0x7a => ((sym - 0x20) as u8 as char).to_string(),
                0x41..=0x5a => (sym as u8 as char).to_string(),
                _ => return None,
            })
        }
        thread_local! {
            static KB: RefCell<Option<Option<Kb>>> = const { RefCell::new(None) };
        }
        KB.with(|k| {
            let mut k = k.borrow_mut();
            if k.is_none() {
                *k = Some(open());
            }
            let Some(kb) = k.as_ref().and_then(|x| x.as_ref()) else { return Vec::new() };
            let Some(reply) = kb.conn.query_keymap().ok().and_then(|c| c.reply().ok()) else {
                // The connection broke (X server restarted): try again on the next poll.
                *k = None;
                return Vec::new();
            };
            let mut out = Vec::new();
            for (i, byte) in reply.keys.iter().enumerate() {
                for bit in 0..8 {
                    if byte & (1 << bit) == 0 {
                        continue;
                    }
                    let code = i * 8 + bit;
                    if code < kb.min as usize {
                        continue;
                    }
                    if let Some(n) = kb.syms.get(code - kb.min as usize).and_then(|s| s.iter().find_map(|&y| name(y))) {
                        out.push(n);
                    }
                }
            }
            out
        })
    }

    /// The same key codes the Windows side uses, matched by key name.
    pub fn key_down(vk: i32) -> bool {
        let fixed: &[&str] = match vk {
            0x10 => &["LShift", "RShift", "Shift"],
            0x11 => &["LControl", "RControl", "Control"],
            0x12 => &["LAlt", "RAlt", "Alt", "LOption", "ROption", "Option"],
            0x1B => &["Escape"],
            0x20 => &["Space"],
            0x0D => &["Enter", "Return"],
            0x09 => &["Tab"],
            0x5B => &["LMeta", "Meta", "Command", "LCommand"],
            0x5C => &["RMeta", "RCommand"],
            0x14 => &["CapsLock"],
            0xA0 => &["LShift"],
            0xA1 => &["RShift"],
            0xA2 => &["LControl"],
            0xA3 => &["RControl"],
            0xA4 => &["LAlt", "LOption"],
            0xA5 => &["RAlt", "ROption"],
            _ => &[],
        };
        let dynamic: Option<String> = match vk {
            0x30..=0x39 => Some(format!("Key{}", vk - 0x30)),
            0x41..=0x5A => Some(((vk as u8) as char).to_string()),
            0x70..=0x7B => Some(format!("F{}", vk - 0x70 + 1)),
            _ => None,
        };
        let keys = held();
        keys.iter().any(|k| fixed.contains(&k.as_str()) || dynamic.as_deref() == Some(k.as_str()))
    }

    /// The text on the clipboard, to put back after a paste.
    #[derive(Default, Clone)]
    pub struct SavedClip {
        text: Option<String>,
    }

    impl SavedClip {
        pub fn is_empty(&self) -> bool {
            self.text.is_none()
        }
    }

    pub fn clipboard_save(_rich: bool) -> SavedClip {
        SavedClip { text: arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()) }
    }

    pub fn clipboard_restore(s: &SavedClip) -> bool {
        match &s.text {
            Some(t) => arboard::Clipboard::new().ok().map(|mut c| c.set_text(t.clone()).is_ok()).unwrap_or(false),
            None => false,
        }
    }

    fn wayland() -> bool {
        cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
    }

    fn run_tool(program: &str, args: &[&str]) -> bool {
        crate::cli::find_program(program, "").is_some()
            && std::process::Command::new(program).args(args).status().map(|s| s.success()).unwrap_or(false)
    }

    /// Type text key by key. On Wayland desktops wtype or ydotool is used when installed.
    pub fn type_text(text: &str, _newline_shift: bool) -> bool {
        if wayland() && (run_tool("wtype", &["--", text]) || run_tool("ydotool", &["type", "--", text])) {
            return true;
        }
        use enigo::{Enigo, Keyboard, Settings};
        let Ok(mut e) = Enigo::new(&Settings::default()) else { return false };
        e.text(text).is_ok()
    }

    pub fn release_held_modifiers() {
        let t0 = Instant::now();
        while (key_down(0x10) || key_down(0x11) || key_down(0x12) || key_down(0x5B)) && t0.elapsed() < Duration::from_millis(800) {
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// The selected text: copy it (Cmd/Ctrl+C) and see what lands on the clipboard; the clipboard
    /// is put back afterwards.
    pub fn copy_selection() -> Option<String> {
        use enigo::{Direction, Enigo, Key, Keyboard, Settings};
        let mut cb = arboard::Clipboard::new().ok()?;
        let old = cb.get_text().ok();
        let marker = format!("quietflow-{}", std::process::id());
        cb.set_text(marker.clone()).ok()?;
        release_held_modifiers();
        let mut e = Enigo::new(&Settings::default()).ok()?;
        let modifier = if cfg!(target_os = "macos") { Key::Meta } else { Key::Control };
        let _ = e.key(modifier, Direction::Press);
        let _ = e.key(Key::Unicode('c'), Direction::Click);
        let _ = e.key(modifier, Direction::Release);
        std::thread::sleep(Duration::from_millis(250));
        let got = cb.get_text().ok();
        if let Some(o) = old {
            let _ = cb.set_text(o);
        }
        got.filter(|t| *t != marker && !t.trim().is_empty())
    }

    pub fn is_desktop(_h: isize) -> bool {
        false
    }

    pub fn window_titles() -> Vec<String> {
        Vec::new()
    }

    pub fn send_keys(_seq: &[(u16, bool)]) -> bool {
        false
    }

    /// Windows only: other systems have no privilege wall between windows like UIPI.
    pub fn paste_blocked_by_uipi(_h: isize) -> bool {
        false
    }

    /// Not measured on other systems (downloads then simply report a full disk if it happens).
    pub fn free_bytes(_path: &std::path::Path) -> Option<u64> {
        None
    }

    /// Cmd+V on macOS, Ctrl+V on Linux (through wtype or ydotool on Wayland desktops when installed).
    pub fn paste_shortcut() -> bool {
        use enigo::{Direction, Enigo, Key, Keyboard, Settings};
        if wayland() && (run_tool("wtype", &["-M", "ctrl", "v", "-m", "ctrl"]) || run_tool("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"])) {
            return true;
        }
        let Ok(mut e) = Enigo::new(&Settings::default()) else { return false };
        #[cfg(target_os = "macos")]
        let modifier = Key::Meta;
        #[cfg(not(target_os = "macos"))]
        let modifier = Key::Control;
        let a = e.key(modifier, Direction::Press).is_ok();
        std::thread::sleep(Duration::from_millis(super::COMBO_HOLD_MS));
        let b = e.key(Key::Unicode('v'), Direction::Click).is_ok();
        let c = e.key(modifier, Direction::Release).is_ok();
        a && b && c
    }

    pub fn find_window(_title: &str) -> isize {
        0
    }
    pub fn close_other_instances() -> usize {
        0
    }
    pub fn set_clipboard(text: &str, html_fragment: Option<&str>) -> bool {
        let Ok(mut cb) = arboard::Clipboard::new() else { return false };
        match html_fragment {
            Some(h) => cb.set_html(h, Some(text)).is_ok(),
            None => cb.set_text(text).is_ok(),
        }
    }
    pub fn clipboard_seq() -> u32 {
        0
    }
    pub fn shape_window(_h: isize, _l: i32, _t: i32, _r: i32, _b: i32, _radius: i32) {}
    pub fn foreground() -> isize {
        0
    }
    pub fn window_info(_h: isize) -> (String, String) {
        (String::new(), String::new())
    }
    pub fn focus(_h: isize) -> bool {
        false
    }
}

pub use imp::*;

pub const VK_SHIFT: i32 = 0x10;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12;
pub const VK_ESCAPE: i32 = 0x1B;
pub const VK_SPACE: i32 = 0x20;
pub const VK_LWIN: i32 = 0x5B;
pub const VK_RWIN: i32 = 0x5C;
pub const VK_F9: i32 = 0x78;
pub const VK_RCONTROL: i32 = 0xA3;
pub const VK_RMENU: i32 = 0xA5;
pub const VK_LMENU: i32 = 0xA4;
pub const VK_V: u16 = 0x56;
pub const VK_INSERT: u16 = 0x2D;
/// A key code Windows gives no meaning to. A tap of it while Win or Alt is held makes Windows
/// treat that key as part of a combination, so letting go opens neither Start nor the menu bar.
pub const VK_MASK: u16 = 0xE8;

/// Stop Windows opening Start (Win) or the menu bar (Alt) when the shortcut is let go.
pub fn mask_shortcut() {
    send_keys(&[(VK_MASK, false), (VK_MASK, true)]);
}
/// Another program may hold the clipboard for a moment: how many times to try opening it, and
/// the pause between tries.
pub const CLIPBOARD_TRIES: u32 = 10;
pub const CLIPBOARD_RETRY_MS: u64 = 20;

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn own_integrity_level_can_be_read() {
        assert!(super::own_integrity_level().is_some());
    }
}
pub const WS_EX_NOACTIVATE: isize = 0x0800_0000;
pub const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
/// Refocusing the window to paste into.
pub const SW_RESTORE: i32 = 9;
pub const GA_ROOT: u32 = 2;
/// Pause after un-minimising the target window, so it has finished appearing.
pub const RESTORE_WAIT_MS: u64 = 150;
/// How often to check whether the window has come to the front, and how many times.
pub const FOCUS_CHECK_MS: u64 = 100;
pub const FOCUS_TRIES: u32 = 12;
/// Marks every key press QuietFlow sends, so its own shortcut listener can ignore them.
pub const INJECT_TAG: usize = 0x51F7_0A3D;
/// How long a key combination is held before release.
pub const COMBO_HOLD_MS: u64 = 40;
/// Programs that get Shift+Insert instead of Ctrl+V: Windows' consoles and terminals.
pub const SHIFT_INSERT_APPS: &[&str] = &["cmd.exe", "conhost.exe", "windowsterminal.exe", "powershell.exe", "pwsh.exe"];

pub fn modifiers_held() -> bool {
    [VK_CONTROL, VK_SHIFT].iter().any(|k| key_down(*k))
}

/// Enter (or Shift+Enter) in the app in front: "press Enter after" and the spoken "send".
pub fn press_enter(shift: bool) -> bool {
    #[cfg(windows)]
    {
        if shift {
            press_combo(&[VK_SHIFT as u16, 0x0D])
        } else {
            press_combo(&[0x0D])
        }
    }
    #[cfg(not(windows))]
    {
        use enigo::{Direction, Enigo, Key, Keyboard, Settings};
        let Ok(mut e) = Enigo::new(&Settings::default()) else { return false };
        if shift {
            let _ = e.key(Key::Shift, Direction::Press);
        }
        let ok = e.key(Key::Return, Direction::Click).is_ok();
        if shift {
            let _ = e.key(Key::Shift, Direction::Release);
        }
        ok
    }
}

/// Undo in the app in front (Ctrl+Z, Cmd+Z): "Use original" swaps the cleaned text for what was said.
pub fn press_undo() -> bool {
    #[cfg(windows)]
    {
        press_combo(&[VK_CONTROL as u16, 0x5A])
    }
    #[cfg(not(windows))]
    {
        use enigo::{Direction, Enigo, Key, Keyboard, Settings};
        let Ok(mut e) = Enigo::new(&Settings::default()) else { return false };
        let m = if cfg!(target_os = "macos") { Key::Meta } else { Key::Control };
        let _ = e.key(m, Direction::Press);
        let ok = e.key(Key::Unicode('z'), Direction::Click).is_ok();
        let _ = e.key(m, Direction::Release);
        ok
    }
}

/// Press all keys in order, hold, release in reverse order.
pub fn press_combo(keys: &[u16]) -> bool {
    let downs: Vec<(u16, bool)> = keys.iter().map(|k| (*k, false)).collect();
    if !send_keys(&downs) {
        return false;
    }
    std::thread::sleep(std::time::Duration::from_millis(COMBO_HOLD_MS));
    let ups: Vec<(u16, bool)> = keys.iter().rev().map(|k| (*k, true)).collect();
    send_keys(&ups)
}

/// macOS / Linux: the system paste shortcut.
#[cfg(not(windows))]
pub fn press_paste(_exe: &str) -> bool {
    paste_shortcut()
}

/// Paste into the active window. An Alt or Win key that is still held would turn the paste keys
/// into a different shortcut, so it is let go first (with the masking key, so neither Start nor
/// a menu opens); then Ctrl+V, or Shift+Insert in consoles, is pressed.
#[cfg(windows)]
pub fn press_paste(exe: &str) -> bool {
    release_win_alt();
    let ctrl = VK_CONTROL as u16;
    let e = exe.to_lowercase();
    if SHIFT_INSERT_APPS.iter().any(|a| e == *a) {
        press_combo(&[VK_SHIFT as u16, VK_INSERT])
    } else {
        press_combo(&[ctrl, VK_V])
    }
}
