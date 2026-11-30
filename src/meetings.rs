//! Meetings: meeting notes without a bot joining the call. Your microphone and the computer's own
//! sound are recorded as two separate tracks ("You" and "Others"), so it works with any meeting
//! app. A live transcript grows every 30 seconds; after the call a second, more careful pass runs
//! in the background (you can start another meeting meanwhile), fillers are removed without
//! rewording anyone, and the AI writes notes in the chosen template, never inventing owners or
//! deadlines. Earlier meetings can be searched, asked about (with links to the meeting and time),
//! played back, exported (Markdown, text, JSON, SRT/VTT captions) and imported from other tools.

use crate::audio::{self, Background, Recorder};
use crate::controller::{Live, ToastKind};
use crate::store::{now, Settings};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// A live piece is transcribed every this many seconds.
pub const CHUNK_SECS: f32 = 30.0;
/// "What did I miss?" looks back this far.
pub const RECAP_SECS: f32 = 300.0;

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Seg {
    /// Seconds from the start.
    pub t: f32,
    pub end: f32,
    /// "You", "Others", or a name.
    pub who: String,
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Bookmark {
    pub t: f32,
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Meeting {
    pub id: i64,
    pub title: String,
    pub started: i64,
    pub secs: f32,
    pub template: String,
    pub output: String,
    /// The pre-meeting brief that guides the notes.
    pub brief: String,
    /// The person's own notes, beside the transcript.
    pub notes: String,
    pub segments: Vec<Seg>,
    pub summary: String,
    pub bookmarks: Vec<Bookmark>,
    /// "recording", "finishing", "done" or "failed".
    pub status: String,
    pub error: String,
    pub you_audio: String,
    pub others_audio: String,
    pub imported: bool,
    /// Questions asked about this meeting and the answers (continue it as a conversation).
    pub chat: Vec<(String, String)>,
}

pub fn dir() -> PathBuf {
    crate::store::data_dir().join("meetings")
}

fn path(id: i64) -> PathBuf {
    dir().join(format!("{id}.json"))
}

pub fn save(m: &Meeting) {
    let _ = std::fs::create_dir_all(dir());
    if let Ok(t) = serde_json::to_string_pretty(m) {
        let tmp = path(m.id).with_extension("json.tmp");
        if std::fs::write(&tmp, t).is_ok() {
            let _ = std::fs::rename(&tmp, path(m.id));
        }
    }
}

pub fn load(id: i64) -> Option<Meeting> {
    serde_json::from_str(&std::fs::read_to_string(path(id)).ok()?).ok()
}

/// Every saved meeting, newest first.
pub fn list() -> Vec<Meeting> {
    let mut v: Vec<Meeting> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect();
    v.sort_by_key(|m: &Meeting| -m.started);
    v
}

pub fn delete(id: i64) {
    if let Some(m) = load(id) {
        for a in [&m.you_audio, &m.others_audio] {
            if !a.is_empty() {
                let _ = std::fs::remove_file(dir().join(a));
            }
        }
    }
    let _ = std::fs::remove_file(path(id));
}

pub fn stamp(t: f32) -> String {
    let s = t.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn transcript_text(segs: &[Seg]) -> String {
    segs.iter().map(|s| format!("[{}] {}: {}", stamp(s.t), s.who, s.text)).collect::<Vec<_>>().join("\n")
}

// ---------------------------------------------------------------- recording

struct Active {
    id: i64,
    started: Instant,
    mic: Background,
    sys: Option<Background>,
    sys_error: Option<String>,
    mic_done: usize,
    sys_done: usize,
    chunk_start: f32,
    last_chunk: Instant,
    segs: Arc<Mutex<Vec<Seg>>>,
    busy: Arc<AtomicBool>,
    bookmarks: Vec<Bookmark>,
    brief: String,
    notes: String,
    template: String,
    output: String,
}

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
static FINISHING: AtomicUsize = AtomicUsize::new(0);

pub fn is_recording() -> bool {
    ACTIVE.lock().map(|a| a.is_some()).unwrap_or(false)
}

pub fn finishing() -> usize {
    FINISHING.load(Ordering::Relaxed)
}

/// What the Meetings page shows while recording.
pub struct LiveView {
    pub id: i64,
    pub secs: f32,
    pub you_level: f32,
    pub others_level: f32,
    pub segments: Vec<Seg>,
    pub bookmarks: Vec<Bookmark>,
    pub others_note: Option<String>,
    pub brief: String,
    pub notes: String,
}

pub fn live_view() -> Option<LiveView> {
    let a = ACTIVE.lock().ok()?;
    let a = a.as_ref()?;
    Some(LiveView {
        id: a.id,
        secs: a.started.elapsed().as_secs_f32(),
        you_level: a.mic.level(),
        others_level: a.sys.as_ref().map(|s| s.level()).unwrap_or(0.0),
        segments: a.segs.lock().map(|s| s.clone()).unwrap_or_default(),
        bookmarks: a.bookmarks.clone(),
        others_note: a.sys_error.clone(),
        brief: a.brief.clone(),
        notes: a.notes.clone(),
    })
}

pub fn set_live_notes(notes: &str) {
    if let Ok(mut a) = ACTIVE.lock() {
        if let Some(a) = a.as_mut() {
            a.notes = notes.to_string();
        }
    }
}

/// Start recording a meeting (both tracks).
pub fn start(st: &Settings, brief: &str) -> Result<(), String> {
    if crate::system::policy().meetings_off {
        return Err("Your organisation has turned meeting recording off on this computer.".into());
    }
    let mut a = ACTIVE.lock().map_err(|_| "busy")?;
    if a.is_some() {
        return Err("A meeting is already being recorded.".into());
    }
    let mut mics = vec![st.mic.clone()];
    mics.extend(st.mic_order.iter().cloned());
    let mic = Background::start(move || Recorder::start_ranked(&mics))?;
    let (sys, sys_error) = if st.meeting_system_audio {
        match Background::start(Recorder::start_system_audio) {
            Ok(r) => (Some(r), None),
            Err(e) => (None, Some(e)),
        }
    } else {
        (None, Some("Recording the computer's sound is off in Settings, so only your microphone is recorded.".into()))
    };
    let id = now();
    let m = Meeting {
        id,
        title: format!("Meeting {}", chrono::Local::now().format("%-d %b %H:%M")),
        started: id,
        template: st.meeting_template.clone(),
        output: st.meeting_output.clone(),
        brief: brief.to_string(),
        status: "recording".into(),
        ..Default::default()
    };
    save(&m);
    *a = Some(Active {
        id,
        started: Instant::now(),
        mic,
        sys,
        sys_error,
        mic_done: 0,
        sys_done: 0,
        chunk_start: 0.0,
        last_chunk: Instant::now(),
        segs: Arc::new(Mutex::new(Vec::new())),
        busy: Arc::new(AtomicBool::new(false)),
        bookmarks: vec![],
        brief: brief.to_string(),
        notes: String::new(),
        template: st.meeting_template.clone(),
        output: st.meeting_output.clone(),
    });
    crate::system::log("meeting recording started");
    Ok(())
}

fn speech_cfg(st: &Settings) -> crate::store::ServiceCfg {
    let mut cfg = st.speech.clone();
    if cfg.preset == "local_whisper" && !st.meeting_model.trim().is_empty() && crate::local_whisper::model_installed(&st.meeting_model) {
        cfg.model = st.meeting_model.clone();
    }
    cfg
}

fn recognise(st: &Settings, pcm: &[f32]) -> String {
    if audio::rms(pcm) < crate::controller::SILENCE_RMS {
        return String::new();
    }
    let o = crate::providers::SpeechOpts {
        language: st.language.clone(),
        hint: st_dictionary_hint(),
        speed: "balanced".into(),
        translate: false,
        threads: st.whisper_threads,
        gpu: st.whisper_gpu,
    };
    crate::providers::transcribe_with(&speech_cfg(st), &o, &audio::wav_bytes(pcm)).unwrap_or_default()
}

fn st_dictionary_hint() -> String {
    crate::store::Store::load().dictionary.join(", ")
}

/// Call often (the Meetings page and the main window do): every 30 s the newest piece of both
/// tracks is transcribed in the background.
pub fn tick(st: &Settings) {
    let mut g = match ACTIVE.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let Some(a) = g.as_mut() else { return };
    if a.last_chunk.elapsed().as_secs_f32() < CHUNK_SECS || a.busy.load(Ordering::Relaxed) {
        return;
    }
    a.last_chunk = Instant::now();
    let mic = a.mic.since(a.mic_done);
    a.mic_done += mic.len();
    let (mrate, sys, srate) = (a.mic.rate, a.sys.as_ref().map(|s| s.since(a.sys_done)).unwrap_or_default(), a.sys.as_ref().map(|s| s.rate).unwrap_or(16000));
    a.sys_done += sys.len();
    let t0 = a.chunk_start;
    let secs = mic.len() as f32 / mrate.max(1) as f32;
    a.chunk_start += secs;
    let (segs, busy, st) = (a.segs.clone(), a.busy.clone(), st.clone());
    busy.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        let you = cleanup_line(&recognise(&st, &audio::resample_16k(&mic, mrate)));
        let others = cleanup_line(&recognise(&st, &audio::resample_16k(&sys, srate)));
        let mut s = segs.lock().unwrap();
        if !you.is_empty() {
            s.push(Seg { t: t0, end: t0 + secs, who: "You".into(), text: you });
        }
        if !others.is_empty() {
            s.push(Seg { t: t0, end: t0 + secs, who: "Others".into(), text: others });
        }
        busy.store(false, Ordering::Relaxed);
    });
}

fn cleanup_line(t: &str) -> String {
    let t = crate::cleanup::polish(t);
    // Whisper's markers for silence or music aren't words.
    if t.starts_with('[') && t.ends_with(']') || t.starts_with('(') && t.ends_with(')') {
        return String::new();
    }
    t
}

/// A bookmark at this moment of the meeting being recorded.
pub fn bookmark_now(label: &str) -> String {
    let mut g = ACTIVE.lock().unwrap();
    match g.as_mut() {
        Some(a) => {
            let t = a.started.elapsed().as_secs_f32();
            a.bookmarks.push(Bookmark { t, label: label.to_string() });
            format!("Bookmarked {}", stamp(t))
        }
        None => "Bookmarks work while a meeting is being recorded.".into(),
    }
}

/// Stop recording; the second pass and the notes run in the background.
pub fn stop(store: Arc<Mutex<crate::store::Store>>, live: Arc<Mutex<Live>>, wake: Arc<dyn Fn() + Send + Sync>) -> Option<i64> {
    let a = ACTIVE.lock().ok()?.take()?;
    let id = a.id;
    let secs = a.started.elapsed().as_secs_f32();
    let (mic, mrate) = a.mic.stop();
    let (sys, srate) = a.sys.map(|s| s.stop()).unwrap_or_default();
    let live_segs = a.segs.lock().map(|s| s.clone()).unwrap_or_default();
    let mut m = load(id).unwrap_or_default();
    m.id = id;
    m.started = id;
    m.secs = secs;
    m.status = "finishing".into();
    m.segments = live_segs;
    m.bookmarks = a.bookmarks;
    m.notes = a.notes;
    m.brief = a.brief;
    m.template = a.template;
    m.output = a.output;
    let _ = std::fs::create_dir_all(dir());
    let you = audio::resample_16k(&mic, mrate);
    let others = audio::resample_16k(&sys, srate.max(1));
    m.you_audio = format!("{id}-you.wav");
    let _ = std::fs::write(dir().join(&m.you_audio), audio::wav_bytes(&you));
    if !others.is_empty() {
        m.others_audio = format!("{id}-others.wav");
        let _ = std::fs::write(dir().join(&m.others_audio), audio::wav_bytes(&others));
    }
    save(&m);
    FINISHING.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        let st = store.lock().unwrap().settings.clone();
        let result = finalize(&mut m, &st);
        FINISHING.fetch_sub(1, Ordering::Relaxed);
        let mut l = live.lock().unwrap();
        match result {
            Ok(()) => {
                l.toast(ToastKind::Good, format!("Meeting notes are ready: {}", m.title));
                crate::system::notify("Meeting notes are ready", &m.title);
            }
            Err(e) => l.toast(ToastKind::Bad, format!("The meeting was saved, but the notes failed: {e}")),
        }
        drop(l);
        wake();
    });
    Some(id)
}

/// The second pass (whole tracks, with timings when Whisper runs on this PC), bookmarks said out
/// loud, tidying, and the notes.
pub fn finalize(m: &mut Meeting, st: &Settings) -> Result<(), String> {
    let mut segs: Vec<Seg> = Vec::new();
    let local = st.speech.preset == "local_whisper" && crate::local_whisper::program_path().is_some();
    for (file, who) in [(&m.you_audio, "You"), (&m.others_audio, "Others")] {
        if file.is_empty() {
            continue;
        }
        let p = dir().join(file);
        if local {
            let o = crate::local_whisper::Opts {
                language: st.language.clone(),
                model: speech_cfg(st).model,
                prompt: st_dictionary_hint(),
                threads: st.whisper_threads,
                gpu: st.whisper_gpu,
                ..Default::default()
            };
            if let Ok(found) = crate::local_whisper::segments(&p, &o) {
                segs.extend(found.into_iter().map(|s| Seg { t: s.start, end: s.end, who: who.into(), text: cleanup_line(&s.text) }));
                continue;
            }
        }
        // Cloud services, or no timings: 30-second pieces.
        if let Ok((pcm, _)) = audio::read_wav(&p) {
            let step = (CHUNK_SECS * audio::RATE as f32) as usize;
            for (k, piece) in pcm.chunks(step).enumerate() {
                let text = cleanup_line(&recognise(st, piece));
                if !text.is_empty() {
                    let t = k as f32 * CHUNK_SECS;
                    segs.push(Seg { t, end: t + piece.len() as f32 / audio::RATE as f32, who: who.into(), text });
                }
            }
        }
    }
    segs.retain(|s| !s.text.trim().is_empty());
    if !segs.is_empty() {
        segs.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        m.segments = segs;
    }
    // "Bookmark that" said out loud.
    for s in m.segments.iter_mut() {
        let l = s.text.to_lowercase();
        if l.contains("bookmark that") || l.contains("bookmark this") {
            m.bookmarks.push(Bookmark { t: s.t, label: "Said “bookmark that”".into() });
        }
    }
    m.bookmarks.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    if m.segments.is_empty() {
        m.status = "done".into();
        m.summary = "Nothing was said loud enough to transcribe.".into();
        save(m);
        return Ok(());
    }
    let r = summarize(m, st);
    match &r {
        Ok(s) => {
            m.summary = s.clone();
            let first = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").trim_start_matches("Title:").trim();
            if !first.is_empty() && first.chars().count() < 90 {
                m.title = first.to_string();
            }
            m.status = "done".into();
        }
        Err(e) => {
            m.status = "done".into();
            m.error = e.clone();
        }
    }
    save(m);
    r.map(|_| ())
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max * 2 / 3).collect();
    let tail: String = s.chars().rev().take(max / 3).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{head}\n[…]\n{tail}")
}

pub fn summarize(m: &Meeting, st: &Settings) -> Result<String, String> {
    let sys = crate::prompt::meeting_summary(&m.template, &m.output, &m.brief);
    let mut user = clip(&transcript_text(&m.segments), 60_000);
    if !m.notes.trim().is_empty() {
        user.push_str(&format!("\n\nThe user's own notes:\n{}", m.notes.trim()));
    }
    if !m.bookmarks.is_empty() {
        let b: Vec<String> = m.bookmarks.iter().map(|b| format!("[{}] {}", stamp(b.t), b.label)).collect();
        user.push_str(&format!("\n\nMoments the user bookmarked: {}", b.join(", ")));
    }
    crate::providers::chat(&st.cleanup, &sys, &user, "quality").map(|s| crate::prompt::tidy(&s))
}

/// "What did I miss?" during a meeting: the last five minutes in a few lines.
pub fn what_did_i_miss(st: &Settings) -> Result<String, String> {
    let v = live_view().ok_or("No meeting is being recorded.")?;
    let from = (v.secs - RECAP_SECS).max(0.0);
    let recent: Vec<Seg> = v.segments.into_iter().filter(|s| s.t >= from).collect();
    if recent.is_empty() {
        return Ok("Nothing has been transcribed in the last few minutes yet (it updates every 30 seconds).".into());
    }
    let sys = "Summarise what was said in this part of a meeting in three to five short bullet points, so someone who \
               drifted off can catch up. Don't invent anything. Plain text.";
    crate::providers::chat(&st.cleanup, sys, &transcript_text(&recent), "fast").map(|s| crate::prompt::tidy(&s))
}

/// Questions worth asking now, from the last minutes of the meeting.
pub fn suggest_questions(st: &Settings) -> Result<String, String> {
    let v = live_view().ok_or("No meeting is being recorded.")?;
    let from = (v.secs - RECAP_SECS).max(0.0);
    let recent: Vec<Seg> = v.segments.into_iter().filter(|s| s.t >= from).collect();
    if recent.is_empty() {
        return Ok("Nothing to go on yet: the transcript updates every 30 seconds.".into());
    }
    let mut sys = String::from(
        "From this part of a meeting, suggest two or three short, useful questions the user (\"You\") could ask next, \
         and one thing they may want to clarify. Plain text, one per line, starting with \"- \".",
    );
    if !v.brief.is_empty() {
        sys.push_str(&format!(" The user's goal for the meeting: {}", v.brief));
    }
    crate::providers::chat(&st.cleanup, &sys, &transcript_text(&recent), "fast").map(|s| crate::prompt::tidy(&s))
}

/// Ask about one meeting; earlier questions about it are kept, so it continues as a conversation.
pub fn ask_meeting(m: &mut Meeting, question: &str, st: &Settings) -> Result<String, String> {
    let sys = "Answer the user's question about this meeting from its transcript and notes only. Cite the time of what \
               you rely on as [mm:ss]. If the transcript doesn't say, say so. Plain text.";
    let mut user = format!("Meeting: {}\nSummary:\n{}\n\nTranscript:\n{}\n", m.title, m.summary, clip(&transcript_text(&m.segments), 50_000));
    for (q, a) in m.chat.iter().rev().take(6).rev() {
        user.push_str(&format!("\nEarlier question: {q}\nEarlier answer: {a}\n"));
    }
    user.push_str(&format!("\nQuestion: {question}"));
    let a = crate::providers::chat(&st.cleanup, sys, &user, "quality").map(|s| crate::prompt::tidy(&s))?;
    m.chat.push((question.to_string(), a.clone()));
    save(m);
    Ok(a)
}

/// The assistant asked about "the last meeting".
pub fn ask_latest(question: &str, st: &Settings) -> Option<Result<String, String>> {
    let mut m = list().into_iter().find(|m| m.status == "done")?;
    Some(ask_meeting(&mut m, question, st).map(|a| format!("{a}\n(From: {})", m.title)))
}

/// Meetings whose words match, best first: (meeting, matching lines).
pub fn search(q: &str) -> Vec<(Meeting, Vec<String>)> {
    let terms: Vec<String> = q.to_lowercase().split_whitespace().filter(|w| w.len() > 2).map(String::from).collect();
    if terms.is_empty() {
        return vec![];
    }
    let mut scored: Vec<(usize, Meeting, Vec<String>)> = list()
        .into_iter()
        .filter_map(|m| {
            let mut hits = Vec::new();
            let mut score = 0;
            for s in &m.segments {
                let l = s.text.to_lowercase();
                let n = terms.iter().filter(|t| l.contains(t.as_str())).count();
                if n > 0 {
                    score += n;
                    if hits.len() < 6 {
                        hits.push(format!("[{}] {}: {}", stamp(s.t), s.who, s.text));
                    }
                }
            }
            let sl = format!("{} {} {}", m.title, m.summary, m.notes).to_lowercase();
            score += terms.iter().filter(|t| sl.contains(t.as_str())).count() * 2;
            (score > 0).then_some((score, m, hits))
        })
        .collect();
    scored.sort_by_key(|(s, ..)| std::cmp::Reverse(*s));
    scored.into_iter().map(|(_, m, h)| (m, h)).collect()
}

/// Ask anything across past meetings; the answer names its sources. Returns (answer, meeting ids used).
pub fn ask_all(question: &str, st: &Settings) -> Result<(String, Vec<i64>), String> {
    let found = search(question);
    let pick: Vec<(Meeting, Vec<String>)> = if found.is_empty() { list().into_iter().take(3).map(|m| (m, vec![])).collect() } else { found.into_iter().take(4).collect() };
    if pick.is_empty() {
        return Ok(("There are no meetings yet.".into(), vec![]));
    }
    let mut user = String::new();
    for (m, hits) in &pick {
        user.push_str(&format!(
            "### {} ({})\nSummary:\n{}\nRelevant lines:\n{}\n\n",
            m.title,
            chrono::DateTime::from_timestamp(m.started, 0).map(|d| d.with_timezone(&chrono::Local).format("%-d %b %Y").to_string()).unwrap_or_default(),
            clip(&m.summary, 3000),
            hits.join("\n")
        ));
    }
    user.push_str(&format!("Question: {question}"));
    let sys = "Answer from these meeting notes only. After each fact, name its source as (Meeting title, mm:ss) when a \
               time is given. If the notes don't say, say so. Plain text.";
    let a = crate::providers::chat(&st.cleanup, sys, &user, "quality").map(|s| crate::prompt::tidy(&s))?;
    Ok((a, pick.iter().map(|(m, _)| m.id).collect()))
}

/// Play both tracks together.
pub fn play(m: &Meeting) {
    let read = |f: &str| if f.is_empty() { vec![] } else { audio::read_wav(&dir().join(f)).map(|r| r.0).unwrap_or_default() };
    let (a, b) = (read(&m.you_audio), read(&m.others_audio));
    let n = a.len().max(b.len());
    let mixed: Vec<f32> = (0..n).map(|i| (a.get(i).copied().unwrap_or(0.0) + b.get(i).copied().unwrap_or(0.0)).clamp(-1.0, 1.0)).collect();
    audio::play(mixed, audio::RATE);
}

/// "md", "txt", "json", "srt" or "vtt".
pub fn export(m: &Meeting, format: &str) -> String {
    match format {
        "json" => serde_json::to_string_pretty(m).unwrap_or_default(),
        "srt" | "vtt" => {
            let segs: Vec<crate::local_whisper::Segment> = m
                .segments
                .iter()
                .map(|s| crate::local_whisper::Segment { start: s.t, end: s.end.max(s.t + 1.0), text: format!("{}: {}", s.who, s.text) })
                .collect();
            crate::local_whisper::captions(&segs, format)
        }
        "txt" => format!("{}\n\n{}\n\nTranscript\n{}\n", m.title, m.summary, transcript_text(&m.segments)),
        _ => {
            let mut s = format!("# {}\n\n", m.title);
            if !m.summary.is_empty() {
                s.push_str(&format!("## Notes\n\n{}\n\n", m.summary));
            }
            if !m.notes.trim().is_empty() {
                s.push_str(&format!("## My notes\n\n{}\n\n", m.notes.trim()));
            }
            if !m.bookmarks.is_empty() {
                s.push_str("## Bookmarks\n\n");
                for b in &m.bookmarks {
                    s.push_str(&format!("- {} {}\n", stamp(b.t), b.label));
                }
                s.push('\n');
            }
            s.push_str("## Transcript\n\n");
            for seg in &m.segments {
                s.push_str(&format!("**{}** {}: {}\n\n", stamp(seg.t), seg.who, seg.text));
            }
            s
        }
    }
}

fn parse_stamp(s: &str) -> Option<f32> {
    let s = s.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    let nums: Vec<f32> = parts.iter().filter_map(|p| p.trim().parse::<f32>().ok()).collect();
    if nums.len() != parts.len() {
        return None;
    }
    Some(nums.iter().fold(0.0, |acc, n| acc * 60.0 + n))
}

/// Import a transcript from another meeting-notes tool: .vtt, .srt, or plain text / Markdown.
pub fn import(p: &Path) -> Result<Meeting, String> {
    let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
    let mut segs = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        if let Some((a, b)) = lines[i].split_once("-->") {
            let t = parse_stamp(a).unwrap_or(0.0);
            let end = parse_stamp(b.split_whitespace().next().unwrap_or("")).unwrap_or(t);
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() {
                body.push(lines[i].trim());
                i += 1;
            }
            let joined = body.join(" ");
            let (who, said) = match joined.split_once(": ") {
                Some((w, s)) if w.len() < 40 && !w.contains(' ') || w.split_whitespace().count() <= 3 => (w.trim_start_matches("<v ").trim_end_matches('>').to_string(), s.to_string()),
                _ => ("Speaker".to_string(), joined.clone()),
            };
            if !said.trim().is_empty() {
                segs.push(Seg { t, end, who, text: said });
            }
        }
        i += 1;
    }
    if segs.is_empty() {
        for l in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with('#') && *l != "WEBVTT") {
            let (who, said) = match l.split_once(": ") {
                Some((w, s)) if w.split_whitespace().count() <= 3 => (w.to_string(), s.to_string()),
                _ => ("Speaker".to_string(), l.to_string()),
            };
            segs.push(Seg { t: 0.0, end: 0.0, who, text: said });
        }
    }
    if segs.is_empty() {
        return Err("No transcript found in that file.".into());
    }
    let id = now();
    let secs = segs.iter().map(|s| s.end).fold(0.0, f32::max);
    let title = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Imported meeting".into());
    let m = Meeting { id, title, started: id, secs, segments: segs, status: "done".into(), imported: true, template: "general".into(), output: "bullets".into(), ..Default::default() };
    save(&m);
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_captions_and_text() {
        let dir = std::env::temp_dir().join("qf-meeting-test");
        let _ = std::fs::create_dir_all(&dir);
        std::env::set_var("QUIETFLOW_DATA", dir.join("data.json"));
        let vtt = dir.join("standup.vtt");
        std::fs::write(&vtt, "WEBVTT\n\n00:00:01.000 --> 00:00:04.000\nAna: We shipped the build.\n\n00:01:05.500 --> 00:01:08.000\nBen: I'll write the notes by Friday.\n").unwrap();
        let m = import(&vtt).unwrap();
        assert_eq!(m.segments.len(), 2);
        assert_eq!(m.segments[1].who, "Ben");
        assert!((m.segments[1].t - 65.5).abs() < 0.01);
        assert!(export(&m, "srt").contains("00:01:05,500 --> 00:01:08,000\nBen: I'll write the notes by Friday."));
        assert!(export(&m, "md").starts_with("# standup"));
        assert_eq!(search("notes friday").first().map(|x| x.0.id), Some(m.id));
        delete(m.id);
    }

    #[test]
    fn stamps() {
        assert_eq!(stamp(65.0), "01:05");
        assert_eq!(stamp(3725.0), "1:02:05");
        assert_eq!(parse_stamp("00:01:05.500"), Some(65.5));
    }
}
