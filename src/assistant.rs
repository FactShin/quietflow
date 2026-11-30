//! The assistant ("Ask"): hold its shortcut and ask; the selected text is used as context and the
//! answer opens on a card (copy, insert, replace the selection, read aloud). Before asking the AI
//! it handles everyday requests itself: memory you control ("remember that…"), reminders and
//! appointments with plain-language times ("in 20 minutes", "tomorrow at 5", "on Friday"), notes
//! and lists, deleting with a confirmation, and web search. A background check shows reminders
//! (and appointments a few minutes ahead) and notices calls, to offer taking meeting notes.

use crate::controller::{Live, ToastAction, ToastKind};
use crate::store::{now, Note, Reminder, Settings, Store};
use chrono::{DateTime, Datelike, Duration as CDuration, Local, NaiveTime, TimeZone, Weekday};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Something waiting for a "yes" before it is deleted.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    /// "note", "reminder" or "memory".
    pub kind: String,
    pub id: i64,
    pub label: String,
}

pub struct Reply {
    pub text: String,
    pub confirm: Option<Pending>,
}

/// A delete waiting for a spoken "yes" (30 seconds).
static WAITING: Mutex<Option<(Pending, Instant)>> = Mutex::new(None);
pub const CONFIRM_SECS: u64 = 30;

fn reply(t: impl Into<String>) -> Result<Reply, String> {
    Ok(Reply { text: t.into(), confirm: None })
}

fn strip_lead<'a>(q: &'a str, leads: &[&str]) -> Option<&'a str> {
    let l = q.to_lowercase();
    for lead in leads {
        if l.starts_with(lead) {
            return Some(q[lead.len()..].trim_start_matches([',', ':', ' ']).trim());
        }
    }
    None
}

fn clean(q: &str) -> String {
    q.trim().trim_end_matches(['.', '!', '?']).trim().to_string()
}

pub fn answer(question: &str, selection: Option<&str>, store: &Arc<Mutex<Store>>, st: &Settings) -> Result<Reply, String> {
    let q = clean(question);
    let lower = q.to_lowercase();
    if q.is_empty() {
        return reply("I didn't catch a question.");
    }
    // A spoken "yes" / "no" for a delete that is waiting.
    let waiting = WAITING.lock().unwrap().clone();
    if let Some((p, at)) = waiting {
        if at.elapsed() < Duration::from_secs(CONFIRM_SECS) {
            if matches!(lower.as_str(), "yes" | "yes please" | "yeah" | "yep" | "do it" | "delete it" | "confirm") {
                *WAITING.lock().unwrap() = None;
                return reply(confirm(store, &p));
            }
            if matches!(lower.as_str(), "no" | "nope" | "cancel" | "don't" | "no thanks") {
                *WAITING.lock().unwrap() = None;
                return reply("Okay, nothing was deleted.");
            }
        }
    }
    // Memory.
    if st.assistant_memory_on {
        if let Some(m) = strip_lead(&q, &["remember that ", "remember ", "please remember "]) {
            if !m.is_empty() {
                store.lock().unwrap().memories.push(m.to_string());
                store.lock().unwrap().save();
                return reply(format!("Got it. I'll remember that {m}."));
            }
        }
        if let Some(m) = strip_lead(&q, &["forget that ", "forget about ", "forget "]) {
            let words: Vec<String> = m.to_lowercase().split_whitespace().map(String::from).collect();
            let mut st2 = store.lock().unwrap();
            let before = st2.memories.len();
            st2.memories.retain(|x| {
                let xl = x.to_lowercase();
                !words.iter().filter(|w| w.len() > 3).all(|w| xl.contains(w.as_str()))
            });
            let n = before - st2.memories.len();
            st2.save();
            return reply(if n > 0 { "Forgotten.".to_string() } else { "I wasn't remembering anything like that.".to_string() });
        }
        if lower.contains("what do you remember") || lower.contains("what have you remembered") {
            let m = store.lock().unwrap().memories.clone();
            return reply(if m.is_empty() { "Nothing yet. Say “remember that…” to tell me something.".to_string() } else { m.iter().map(|x| format!("- {x}")).collect::<Vec<_>>().join("\n") });
        }
    }
    // Reminders and appointments.
    if let Some(rest) = strip_lead(&q, &["remind me to ", "remind me ", "set a reminder to ", "set a reminder for ", "reminder to "]) {
        return match parse_when(rest, Local::now()) {
            Some((when, task)) => {
                let task = task.trim_start_matches("to ").trim().to_string();
                let task = if task.is_empty() { rest.to_string() } else { task };
                add_reminder(store, &task, when, "reminder");
                reply(format!("I'll remind you to {task} {}.", describe(when)))
            }
            None => reply("When should I remind you? For example: “remind me to call Sam at 4” or “in 20 minutes”."),
        };
    }
    let appt_leads = ["schedule ", "add an appointment ", "add appointment ", "book an appointment ", "put ", "add a meeting ", "add an event "];
    if let Some(rest) = strip_lead(&q, &appt_leads) {
        if let Some((when, what)) = parse_when(rest, Local::now()) {
            let what = what.trim_start_matches("an appointment").trim_start_matches("a meeting").trim();
            let what = what.trim_end_matches(" on my calendar").trim_end_matches(" in my calendar").trim();
            let what = if what.is_empty() { "Appointment" } else { what };
            add_reminder(store, what, when, "appointment");
            return reply(format!("Added “{what}” {}. I'll remind you {} minutes before.", describe(when), st.remind_before_mins));
        }
    }
    if lower.contains("agenda") || lower.contains("my schedule") || lower.contains("my reminders") || lower.starts_with("what's on") || lower.starts_with("what is on") {
        let day = if lower.contains("tomorrow") { 1 } else { 0 };
        return reply(agenda(store, day));
    }
    // Lists and notes.
    if let Some((item, list)) = list_add(&q) {
        let mut sto = store.lock().unwrap();
        let title = format!("{} list", capitalize(&list));
        let line = format!("- [ ] {item}");
        if let Some(n) = sto.notes.iter_mut().find(|n| n.title.eq_ignore_ascii_case(&title)) {
            n.text = format!("{}\n{line}", n.text.trim_end());
            n.ts = now();
        } else {
            sto.notes.insert(0, Note { id: now(), title: title.clone(), text: line, ts: now(), pinned: false });
        }
        sto.save();
        return reply(format!("Added {item} to your {list} list."));
    }
    if let Some(n) = strip_lead(&q, &["make a note that ", "make a note ", "take a note that ", "take a note ", "note that ", "note: ", "write down that ", "write down "]) {
        let title: String = n.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
        let mut sto = store.lock().unwrap();
        sto.notes.insert(0, Note { id: now(), title, text: capitalize(n), ts: now(), pinned: false });
        sto.save();
        return reply("Saved in your Notepad.");
    }
    // Deleting asks first.
    if let Some(rest) = strip_lead(&q, &["delete ", "remove "]) {
        if let Some(p) = find_to_delete(store, rest) {
            *WAITING.lock().unwrap() = Some((p.clone(), Instant::now()));
            return Ok(Reply {
                text: format!("Delete the {} “{}”? Press Yes, or ask again and say “yes” within {CONFIRM_SECS} seconds.", p.kind, p.label),
                confirm: Some(p),
            });
        }
    }
    // A meeting.
    if lower.contains("last meeting") || lower.contains("the meeting") || lower.contains("my meeting") {
        if let Some(a) = crate::meetings::ask_latest(&q, st) {
            return a.map(|t| Reply { text: t, confirm: None });
        }
    }
    // The web, when it's turned on and the question needs it.
    let explicit = strip_lead(&q, &["search the web for ", "search for ", "look up ", "search online for "]).map(String::from);
    let mut sources = String::new();
    if st.web_search != "off" && !st.lockdown && (explicit.is_some() || needs_web(&lower)) {
        let query = explicit.clone().unwrap_or_else(|| q.clone());
        if let Ok(hits) = web_search(&query, st) {
            for (i, h) in hits.iter().take(5).enumerate() {
                sources.push_str(&format!("[{}] {} — {}\n{}\n", i + 1, h.title, h.url, h.snippet));
            }
        }
    }
    let memories = if st.assistant_memory_on { store.lock().unwrap().memories.clone() } else { vec![] };
    let now_s = Local::now().format("%A %-d %B %Y, %H:%M").to_string();
    let mut sys = crate::prompt::assistant(&st.assistant_name, &st.assistant_reply, &memories, &now_s);
    let mut user = String::new();
    if let Some(sel) = selection {
        user.push_str(&format!("Selected text (context):\n<selected>\n{}\n</selected>\n\n", sel.chars().take(8000).collect::<String>()));
    }
    if !sources.is_empty() {
        sys.push_str("\nUse the web results the user message gives, and cite them as [1], [2] with their address.");
        user.push_str(&format!("Web results:\n{sources}\n"));
    }
    user.push_str(&format!("Question: {q}"));
    let text = crate::providers::chat(&st.cleanup, &sys, &user, "quality")?;
    reply(crate::prompt::tidy(&text))
}

/// Act on a confirmed delete.
pub fn confirm(store: &Arc<Mutex<Store>>, p: &Pending) -> String {
    let mut sto = store.lock().unwrap();
    let before = (sto.notes.len(), sto.reminders.len(), sto.memories.len());
    match p.kind.as_str() {
        "note" => sto.notes.retain(|n| n.id != p.id),
        "reminder" => sto.reminders.retain(|r| r.id != p.id),
        _ => sto.memories.retain(|m| *m != p.label),
    }
    let changed = before != (sto.notes.len(), sto.reminders.len(), sto.memories.len());
    sto.save();
    *WAITING.lock().unwrap() = None;
    if changed {
        format!("Deleted the {} “{}”.", p.kind, p.label)
    } else {
        "It was already gone.".into()
    }
}

fn find_to_delete(store: &Arc<Mutex<Store>>, what: &str) -> Option<Pending> {
    let w = what.to_lowercase();
    let w = w.trim_start_matches("the ").trim_start_matches("my ");
    let (kind, rest) = if let Some(r) = w.strip_prefix("note") {
        ("note", r)
    } else if let Some(r) = w.strip_prefix("reminder") {
        ("reminder", r)
    } else if let Some(r) = w.strip_prefix("memory") {
        ("memory", r)
    } else if let Some(r) = w.strip_suffix(" list") {
        ("note", r)
    } else {
        return None;
    };
    let key = rest.trim_start_matches('s').trim().trim_start_matches("called ").trim_start_matches("about ").trim_start_matches("named ").trim().to_string();
    let sto = store.lock().unwrap();
    match kind {
        "note" => sto
            .notes
            .iter()
            .find(|n| key.is_empty() || n.title.to_lowercase().contains(&key) || n.text.to_lowercase().contains(&key))
            .map(|n| Pending { kind: "note".into(), id: n.id, label: n.title.clone() }),
        "reminder" => sto
            .reminders
            .iter()
            .find(|r| key.is_empty() || r.text.to_lowercase().contains(&key))
            .map(|r| Pending { kind: "reminder".into(), id: r.id, label: r.text.clone() }),
        _ => sto
            .memories
            .iter()
            .find(|m| key.is_empty() || m.to_lowercase().contains(&key))
            .map(|m| Pending { kind: "memory".into(), id: 0, label: m.clone() }),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// "add milk to my shopping list" → ("milk", "shopping").
fn list_add(q: &str) -> Option<(String, String)> {
    let l = q.to_lowercase();
    let rest = l.strip_prefix("add ").or_else(|| l.strip_prefix("put "))?;
    let (item, list) = rest.rsplit_once(" to ")?;
    let list = list.trim_start_matches("my ").trim_start_matches("the ").trim_start_matches("our ");
    let list = list.strip_suffix(" list")?;
    let start = q.len() - rest.len();
    let item_orig = &q[start..start + item.len()];
    Some((item_orig.trim().to_string(), list.trim().to_string()))
}

fn add_reminder(store: &Arc<Mutex<Store>>, text: &str, when: DateTime<Local>, kind: &str) {
    let mut sto = store.lock().unwrap();
    let id = now() * 1000 + (sto.reminders.len() as i64 % 1000);
    sto.reminders.push(Reminder { id, text: capitalize(text), due: when.timestamp(), kind: kind.into(), done: false, notified: false });
    sto.reminders.sort_by_key(|r| r.due);
    sto.save();
}

fn describe(when: DateTime<Local>) -> String {
    let today = Local::now().date_naive();
    let day = if when.date_naive() == today {
        "today".to_string()
    } else if Some(when.date_naive()) == today.succ_opt() {
        "tomorrow".to_string()
    } else {
        when.format("on %A %-d %B").to_string()
    };
    format!("{day} at {}", when.format("%-I:%M %p"))
}

fn agenda(store: &Arc<Mutex<Store>>, day_offset: i64) -> String {
    let day = Local::now().date_naive() + CDuration::days(day_offset);
    let sto = store.lock().unwrap();
    let items: Vec<String> = sto
        .reminders
        .iter()
        .filter(|r| !r.done)
        .filter_map(|r| {
            let d = Local.timestamp_opt(r.due, 0).single()?;
            (d.date_naive() == day).then(|| format!("- {} {}", d.format("%-I:%M %p"), r.text))
        })
        .collect();
    let label = if day_offset == 0 { "today" } else { "tomorrow" };
    if items.is_empty() {
        format!("Nothing on your agenda {label}.")
    } else {
        format!("On your agenda {label}:\n{}", items.join("\n"))
    }
}

// ---------------------------------------------------------------- plain-language times

fn number_word(w: &str) -> Option<u32> {
    if let Ok(n) = w.parse::<u32>() {
        return Some(n);
    }
    Some(match w {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "fifteen" => 15,
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "forty-five" => 45,
        "fifty" => 50,
        "sixty" => 60,
        "ninety" => 90,
        _ => return None,
    })
}

fn weekday(w: &str) -> Option<Weekday> {
    Some(match w {
        "monday" => Weekday::Mon,
        "tuesday" => Weekday::Tue,
        "wednesday" => Weekday::Wed,
        "thursday" => Weekday::Thu,
        "friday" => Weekday::Fri,
        "saturday" => Weekday::Sat,
        "sunday" => Weekday::Sun,
        _ => return None,
    })
}

fn month(w: &str) -> Option<u32> {
    ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"]
        .iter()
        .position(|m| *m == w || (w.len() == 3 && m.starts_with(w)))
        .map(|i| i as u32 + 1)
}

/// "5", "5pm", "5:30", "5:30pm", "17:00" (+ an "am"/"pm"/"o'clock" word after it).
fn clock(w: &str, next: Option<&str>) -> Option<(u32, u32, Option<bool>, bool)> {
    let (body, pm_in) = if let Some(b) = w.strip_suffix("pm").or_else(|| w.strip_suffix("p.m.")) {
        (b, Some(true))
    } else if let Some(b) = w.strip_suffix("am").or_else(|| w.strip_suffix("a.m.")) {
        (b, Some(false))
    } else {
        (w, None)
    };
    let (h, m) = match body.split_once(':') {
        Some((h, m)) => (h.parse().ok()?, m.parse().ok()?),
        None => (number_word(body)?, 0),
    };
    if h > 23 || m > 59 {
        return None;
    }
    let (pm, used_next) = match (pm_in, next) {
        (Some(p), _) => (Some(p), false),
        (None, Some("pm" | "p.m.")) => (Some(true), true),
        (None, Some("am" | "a.m.")) => (Some(false), true),
        (None, Some("o'clock" | "oclock")) => (None, true),
        _ => (None, false),
    };
    Some((h, m, pm, used_next))
}

/// Find a time in plain language. Returns the moment and the text with the time words removed.
pub fn parse_when(text: &str, now: DateTime<Local>) -> Option<(DateTime<Local>, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase().trim_matches(|c: char| c == ',' || c == '.' || c == '!' || c == '?').to_string()).collect();
    let mut used = vec![false; words.len()];
    let mut date = now.date_naive();
    let mut time: Option<NaiveTime> = None;
    let mut found = false;
    let mut relative: Option<CDuration> = None;
    let mut i = 0;
    while i < low.len() {
        let w = low[i].as_str();
        let next = low.get(i + 1).map(|s| s.as_str());
        let next2 = low.get(i + 2).map(|s| s.as_str());
        // in 20 minutes / in an hour / in half an hour / in 2 days
        if w == "in" {
            if next == Some("half") && matches!(next2, Some("an" | "a")) && low.get(i + 3).map(|s| s.as_str()) == Some("hour") {
                relative = Some(CDuration::minutes(30));
                used[i..i + 4].iter_mut().for_each(|u| *u = true);
                found = true;
                i += 4;
                continue;
            }
            if let (Some(n), Some(unit)) = (next.and_then(number_word), next2) {
                let d = match unit.trim_end_matches('s') {
                    "minute" | "min" => Some(CDuration::minutes(n as i64)),
                    "hour" => Some(CDuration::hours(n as i64)),
                    "day" => Some(CDuration::days(n as i64)),
                    "week" => Some(CDuration::weeks(n as i64)),
                    _ => None,
                };
                if let Some(d) = d {
                    relative = Some(d);
                    used[i..i + 3].iter_mut().for_each(|u| *u = true);
                    found = true;
                    i += 3;
                    continue;
                }
            }
        }
        match w {
            "today" => {
                used[i] = true;
                found = true;
            }
            "tomorrow" => {
                date = now.date_naive() + CDuration::days(1);
                used[i] = true;
                found = true;
            }
            "tonight" => {
                time = time.or(NaiveTime::from_hms_opt(20, 0, 0));
                used[i] = true;
                found = true;
            }
            "noon" | "midday" => {
                time = NaiveTime::from_hms_opt(12, 0, 0);
                used[i] = true;
                if i > 0 && low[i - 1] == "at" {
                    used[i - 1] = true;
                }
                found = true;
            }
            "this" if matches!(next, Some("morning" | "afternoon" | "evening")) => {
                let h = match next.unwrap() {
                    "morning" => 9,
                    "afternoon" => 15,
                    _ => 19,
                };
                time = time.or(NaiveTime::from_hms_opt(h, 0, 0));
                used[i] = true;
                used[i + 1] = true;
                found = true;
                i += 1;
            }
            "at" if next.is_some() => {
                if let Some((h, m, pm, used_next)) = clock(next.unwrap(), next2) {
                    let mut hh = h;
                    match pm {
                        Some(true) if hh < 12 => hh += 12,
                        Some(false) if hh == 12 => hh = 0,
                        None if (1..=7).contains(&hh) => hh += 12, // "at 5" means the afternoon
                        _ => {}
                    }
                    time = NaiveTime::from_hms_opt(hh, m, 0);
                    used[i] = true;
                    used[i + 1] = true;
                    if used_next {
                        used[i + 2] = true;
                        i += 1;
                    }
                    found = true;
                    i += 1;
                }
            }
            "on" | "next" | "this" if next.and_then(weekday).is_some() => {
                let wd = weekday(next.unwrap()).unwrap();
                let mut d = now.date_naive() + CDuration::days(1);
                while d.weekday() != wd {
                    d += CDuration::days(1);
                }
                if w == "next" && (d - now.date_naive()).num_days() < 7 && d.weekday() == wd && (d - now.date_naive()).num_days() <= 1 {
                    d += CDuration::days(7);
                }
                date = d;
                used[i] = true;
                used[i + 1] = true;
                found = true;
                i += 1;
            }
            _ => {
                if let Some(wd) = weekday(w) {
                    let mut d = now.date_naive() + CDuration::days(1);
                    while d.weekday() != wd {
                        d += CDuration::days(1);
                    }
                    date = d;
                    used[i] = true;
                    found = true;
                } else if let Some(m) = month(w) {
                    // "December 3rd" / "on the 3rd of December" (the day after the month here).
                    if let Some(day) = next.and_then(|n| n.trim_end_matches(|c: char| c.is_alphabetic()).parse::<u32>().ok()) {
                        let mut y = now.year();
                        if let Some(d) = chrono::NaiveDate::from_ymd_opt(y, m, day) {
                            let d = if d < now.date_naive() {
                                y += 1;
                                chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap_or(d)
                            } else {
                                d
                            };
                            date = d;
                            used[i] = true;
                            used[i + 1] = true;
                            if i > 0 && low[i - 1] == "on" {
                                used[i - 1] = true;
                            }
                            found = true;
                            i += 1;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    if !found {
        return None;
    }
    let rest: String = words.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect::<Vec<_>>().join(" ");
    let rest = rest.trim().trim_end_matches([',', '.']).trim().to_string();
    if let Some(d) = relative {
        return Some((now + d, rest));
    }
    let t = time.unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let mut dt = Local.from_local_datetime(&date.and_time(t)).single()?;
    // "at 5" when 5 o'clock today has passed means tomorrow.
    if dt <= now && date == now.date_naive() {
        dt += CDuration::days(1);
    }
    Some((dt, rest))
}

// ---------------------------------------------------------------- web, voice, Voice-edit intents

pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

pub fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") })
        .collect()
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#x27;", "'").replace("&lt;", "<").replace("&gt;", ">").trim().to_string()
}

fn needs_web(q: &str) -> bool {
    ["latest", "news", "today", "current", "price", "weather", "score", "this week", "right now", "who won", "release date", "stock"]
        .iter()
        .any(|k| q.contains(k))
}

/// Search the web with the provider chosen in Settings: DuckDuckGo (no key), Brave, Tavily or a SearXNG server.
pub fn web_search(q: &str, st: &Settings) -> Result<Vec<Hit>, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent("Mozilla/5.0 (QuietFlow)").build();
    match st.web_search.as_str() {
        "brave" => {
            let v: serde_json::Value = agent
                .get(&format!("https://api.search.brave.com/res/v1/web/search?q={}", enc(q)))
                .set("X-Subscription-Token", &st.web_search_key)
                .call()
                .map_err(|e| e.to_string())?
                .into_json()
                .map_err(|e| e.to_string())?;
            Ok(v["web"]["results"].as_array().into_iter().flatten().map(|r| Hit { title: r["title"].as_str().unwrap_or("").into(), url: r["url"].as_str().unwrap_or("").into(), snippet: strip_tags(r["description"].as_str().unwrap_or("")) }).collect())
        }
        "tavily" => {
            let v: serde_json::Value = agent
                .post("https://api.tavily.com/search")
                .send_json(serde_json::json!({"api_key": st.web_search_key, "query": q, "max_results": 5}))
                .map_err(|e| e.to_string())?
                .into_json()
                .map_err(|e| e.to_string())?;
            Ok(v["results"].as_array().into_iter().flatten().map(|r| Hit { title: r["title"].as_str().unwrap_or("").into(), url: r["url"].as_str().unwrap_or("").into(), snippet: r["content"].as_str().unwrap_or("").into() }).collect())
        }
        "searxng" => {
            let base = st.web_search_url.trim().trim_end_matches('/');
            let v: serde_json::Value = agent.get(&format!("{base}/search?q={}&format=json", enc(q))).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())?;
            Ok(v["results"].as_array().into_iter().flatten().map(|r| Hit { title: r["title"].as_str().unwrap_or("").into(), url: r["url"].as_str().unwrap_or("").into(), snippet: r["content"].as_str().unwrap_or("").into() }).collect())
        }
        _ => {
            let html = agent.get(&format!("https://html.duckduckgo.com/html/?q={}", enc(q))).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
            let mut hits = Vec::new();
            for block in html.split("class=\"result__a\"").skip(1).take(6) {
                let href = block.split("href=\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("");
                let url = href.split("uddg=").nth(1).map(|u| dec(u.split('&').next().unwrap_or(""))).unwrap_or_else(|| href.to_string());
                let title = block.split('>').nth(1).and_then(|r| r.split("</a>").next()).map(strip_tags).unwrap_or_default();
                let snippet = block.split("class=\"result__snippet\"").nth(1).and_then(|r| r.split_once('>')).and_then(|(_, r)| r.split("</a>").next()).map(strip_tags).unwrap_or_default();
                if !title.is_empty() {
                    hits.push(Hit { title, url, snippet });
                }
            }
            Ok(hits)
        }
    }
}

/// Voice edit with nothing selected: "search the web for …" opens a search, "open …" opens an
/// app or website. None when it's something to write.
pub fn system_intent(instruction: &str) -> Option<String> {
    let q = clean(instruction);
    if let Some(s) = strip_lead(&q, &["search the web for ", "search for ", "google ", "look up ", "search "]) {
        if !s.is_empty() {
            crate::local_ai::open_url(&format!("https://duckduckgo.com/?q={}", enc(s)));
            return Some(format!("Searching the web for {s}"));
        }
    }
    if let Some(s) = strip_lead(&q, &["open ", "launch ", "start "]) {
        let s = s.trim_end_matches(" app").trim_end_matches(" website").trim();
        if s.is_empty() || s.split_whitespace().count() > 4 {
            return None;
        }
        let site = s.replace(" dot ", ".").replace(' ', "");
        if site.contains('.') && !site.ends_with('.') {
            crate::local_ai::open_url(&format!("https://{}", site.trim_start_matches("https://")));
            return Some(format!("Opening {site}"));
        }
        let ok = open_app(s);
        return Some(if ok { format!("Opening {s}") } else { format!("Couldn't find an app called {s}") });
    }
    None
}

fn open_app(name: &str) -> bool {
    let n = name.to_lowercase();
    let program = match n.as_str() {
        "notepad" => "notepad",
        "calculator" => "calc",
        "paint" => "mspaint",
        "chrome" | "google chrome" => "chrome",
        "edge" | "microsoft edge" => "msedge",
        "firefox" => "firefox",
        "word" | "microsoft word" => "winword",
        "excel" | "microsoft excel" => "excel",
        "powerpoint" => "powerpnt",
        "outlook" => "outlook",
        "terminal" => if cfg!(windows) { "wt" } else { "x-terminal-emulator" },
        "file explorer" | "explorer" | "files" => "explorer",
        "settings" => "ms-settings:",
        other => other,
    };
    if cfg!(windows) {
        std::process::Command::new("cmd").args(["/C", "start", "", program]).spawn().is_ok()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").args(["-a", name]).status().map(|s| s.success()).unwrap_or(false)
    } else {
        std::process::Command::new(program).spawn().is_ok()
    }
}

static SPEAKING: Mutex<Option<std::process::Child>> = Mutex::new(None);

/// Read text aloud with the system's voice (Windows speech, macOS `say`, Linux espeak/spd-say).
pub fn speak(text: &str) {
    stop_speaking();
    let text = text.chars().take(4000).collect::<String>();
    let child = if cfg!(windows) {
        let mut c = std::process::Command::new("powershell");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak([Console]::In.ReadToEnd())",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        Some(c)
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("say");
        c.args(["-f", "-"]);
        Some(c)
    } else if crate::cli::find_program("espeak-ng", "").is_some() {
        let mut c = std::process::Command::new("espeak-ng");
        c.arg("--stdin");
        Some(c)
    } else if crate::cli::find_program("spd-say", "").is_some() {
        let mut c = std::process::Command::new("spd-say");
        c.args(["-w", &text]);
        Some(c)
    } else {
        None
    };
    let Some(mut c) = child else { return };
    c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Ok(mut ch) = c.spawn() {
        if let Some(mut si) = ch.stdin.take() {
            use std::io::Write;
            let _ = si.write_all(text.as_bytes());
        }
        *SPEAKING.lock().unwrap() = Some(ch);
    }
}

pub fn stop_speaking() {
    if let Some(mut c) = SPEAKING.lock().unwrap().take() {
        let _ = c.kill();
    }
}

pub fn speaking() -> bool {
    SPEAKING.lock().unwrap().as_mut().map(|c| matches!(c.try_wait(), Ok(None))).unwrap_or(false)
}

// ---------------------------------------------------------------- background: reminders, calls

/// A call in a meeting app, from the window titles (Windows).
pub fn detect_call(titles: &[String]) -> Option<String> {
    for t in titles {
        let l = t.to_lowercase();
        if l.contains("zoom meeting") || l.contains("zoom webinar") {
            return Some("Zoom".into());
        }
        if l.contains("microsoft teams") && (l.contains("meeting") || l.contains("call")) {
            return Some("Microsoft Teams".into());
        }
        if l.starts_with("meet - ") || l.contains("google meet") {
            return Some("Google Meet".into());
        }
        if l.contains("webex") && l.contains("meeting") {
            return Some("Webex".into());
        }
        if l.contains("huddle") && l.contains("slack") {
            return Some("Slack".into());
        }
    }
    None
}

/// Every 10 s: due reminders (and appointments a few minutes ahead) pop up with a sound; every
/// 20 s, a call in a meeting app brings up the offer to take notes, once per call.
pub fn spawn_scheduler(store: Arc<Mutex<Store>>, live: Arc<Mutex<Live>>, wake: Arc<dyn Fn() + Send + Sync>) {
    std::thread::spawn(move || {
        let mut last_call: Option<String> = None;
        let mut tick = 0u32;
        loop {
            std::thread::sleep(Duration::from_secs(10));
            tick += 1;
            let st = store.lock().unwrap().settings.clone();
            let now_ts = now();
            let mut due: Vec<(String, String)> = Vec::new();
            {
                let mut sto = store.lock().unwrap();
                if sto.locked {
                    continue;
                }
                let mut changed = false;
                for r in sto.reminders.iter_mut().filter(|r| !r.done && !r.notified) {
                    let notify_at = if r.kind == "appointment" { r.due - st.remind_before_mins as i64 * 60 } else { r.due };
                    if now_ts >= notify_at {
                        r.notified = true;
                        changed = true;
                        let when = Local.timestamp_opt(r.due, 0).single().map(|d| d.format("%-I:%M %p").to_string()).unwrap_or_default();
                        due.push(if r.kind == "appointment" {
                            ("Coming up".into(), format!("{} at {when}", r.text))
                        } else {
                            ("Reminder".into(), r.text.clone())
                        });
                    }
                }
                if changed {
                    sto.save();
                }
            }
            for (title, text) in due {
                if st.tones_on {
                    crate::audio::tone(crate::audio::Tone::Reminder);
                }
                crate::system::notify(&title, &text);
                if st.speak_answers {
                    speak(&format!("{title}: {text}"));
                }
                live.lock().unwrap().toast(ToastKind::Info, format!("{title}: {text}"));
                wake();
            }
            if tick % 2 == 0 && st.call_detection && !crate::meetings::is_recording() && !crate::system::policy().meetings_off {
                let titles = crate::winapi::window_titles();
                let call = detect_call(&titles);
                if call.is_some() && call != last_call {
                    let app = call.clone().unwrap_or_default();
                    live.lock().unwrap().toast_with(ToastKind::Info, format!("Looks like you're in a {app} call. Take notes?"), "Start recording", ToastAction::StartMeeting);
                    wake();
                }
                last_call = call;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, mo, d, h, mi, 0).single().unwrap()
    }

    #[test]
    fn plain_language_times() {
        let now = at(2026, 11, 27, 10, 0); // a Friday
        let (t, rest) = parse_when("call Sam in 20 minutes", now).unwrap();
        assert_eq!(t, now + CDuration::minutes(20));
        assert_eq!(rest, "call Sam");
        let (t, rest) = parse_when("call the dentist tomorrow at 5", now).unwrap();
        assert_eq!(t, at(2026, 11, 28, 17, 0));
        assert_eq!(rest, "call the dentist");
        let (t, _) = parse_when("send the report at 9:30 am", now).unwrap();
        assert_eq!(t, at(2026, 11, 28, 9, 30), "9:30 today has passed, so tomorrow");
        let (t, rest) = parse_when("team lunch on Monday at noon", now).unwrap();
        assert_eq!(t, at(2026, 11, 30, 12, 0));
        assert_eq!(rest, "team lunch");
        let (t, _) = parse_when("dinner with Lee on December 3rd at 7pm", now).unwrap();
        assert_eq!(t, at(2026, 12, 3, 19, 0));
        assert!(parse_when("buy milk", now).is_none());
    }

    #[test]
    fn list_and_intent_parsing() {
        assert_eq!(list_add("Add oat milk to my shopping list"), Some(("oat milk".into(), "shopping".into())));
        assert_eq!(list_add("Add a note"), None);
        assert_eq!(detect_call(&["Zoom Meeting".into()]).as_deref(), Some("Zoom"));
        assert_eq!(detect_call(&["Inbox - Outlook".into()]), None);
        assert_eq!(enc("a b&c"), "a+b%26c");
    }
}
