//! Sound from other apps while dictating: lowered or muted when a recording starts and put back exactly as
//! it was when it ends. Windows uses the speaker endpoint's volume; Linux asks PulseAudio/PipeWire
//! (`pactl`); macOS uses AppleScript.

/// What to restore afterwards.
#[derive(Clone, Copy, Debug)]
pub struct Saved {
    level: f32,
    muted: bool,
}

/// Lower ("reduce": to 25 % of its level) or mute ("mute") other sound. None when nothing changed.
pub fn duck(how: &str) -> Option<Saved> {
    if how != "reduce" && how != "mute" {
        return None;
    }
    let (level, muted) = imp::get()?;
    if muted {
        return None; // already silent: nothing to do, nothing to restore
    }
    let ok = if how == "mute" { imp::set_mute(true) } else { imp::set_level(level * 0.25) };
    ok.then_some(Saved { level, muted })
}

pub fn restore(s: Option<Saved>) {
    if let Some(s) = s {
        let _ = imp::set_level(s.level);
        let _ = imp::set_mute(s.muted);
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    fn endpoint() -> Option<IAudioEndpointVolume> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }

    pub fn get() -> Option<(f32, bool)> {
        let v = endpoint()?;
        unsafe {
            let level = v.GetMasterVolumeLevelScalar().ok()?;
            let muted = v.GetMute().ok()?.as_bool();
            Some((level, muted))
        }
    }

    pub fn set_level(x: f32) -> bool {
        let Some(v) = endpoint() else { return false };
        unsafe { v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null()).is_ok() }
    }

    pub fn set_mute(m: bool) -> bool {
        let Some(v) = endpoint() else { return false };
        unsafe { v.SetMute(m, std::ptr::null()).is_ok() }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::Command;

    fn osa(script: &str) -> Option<String> {
        let o = Command::new("osascript").args(["-e", script]).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
    }

    pub fn get() -> Option<(f32, bool)> {
        let level: f32 = osa("output volume of (get volume settings)")?.parse().ok()?;
        let muted = osa("output muted of (get volume settings)")? == "true";
        Some((level / 100.0, muted))
    }

    pub fn set_level(x: f32) -> bool {
        osa(&format!("set volume output volume {}", (x * 100.0).round() as u32)).is_some()
    }

    pub fn set_mute(m: bool) -> bool {
        osa(&format!("set volume output muted {m}")).is_some()
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::process::Command;

    fn pactl(args: &[&str]) -> Option<String> {
        let o = Command::new("pactl").args(args).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
    }

    pub fn get() -> Option<(f32, bool)> {
        let vol = pactl(&["get-sink-volume", "@DEFAULT_SINK@"])?;
        let pct: f32 = vol.split('/').nth(1)?.trim().trim_end_matches('%').trim().parse().ok()?;
        let muted = pactl(&["get-sink-mute", "@DEFAULT_SINK@"])?.contains("yes");
        Some((pct / 100.0, muted))
    }

    pub fn set_level(x: f32) -> bool {
        pactl(&["set-sink-volume", "@DEFAULT_SINK@", &format!("{}%", (x * 100.0).round() as u32)]).is_some()
    }

    pub fn set_mute(m: bool) -> bool {
        pactl(&["set-sink-mute", "@DEFAULT_SINK@", if m { "1" } else { "0" }]).is_some()
    }
}
