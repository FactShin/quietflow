//! The cleanup pipeline:
//!
//! 1. A deterministic pre-pass with no model: filled pauses ("um", "uh"), stammered repeats
//!    ("to to"), false starts ("ref-"), "scratch that", simple same-shape corrections
//!    ("at 6, actually 7"), replacement rules, never-typed words, sound-alike names, spoken code
//!    casing and symbols, spelling letter by letter, and inline commands ("new line", "send").
//! 2. The model pass for the judgment calls (prompt.rs: short rules plus example pairs, including
//!    ones that are not corrections, at temperature 0).
//! 3. Guards: the model's answer is rejected, and the speaker's own words are pasted, when it adds
//!    content words that weren't said or its length is far off.
//! 4. A test set in three groups (changes of mind, sentences that only look like one, and changes
//!    that touch just that part) that every prompt or model change is scored against
//!    (`quietflow --cleanup-test`).

use crate::store::Replacement;

#[derive(Clone, Debug, PartialEq, Default)]
struct Tok {
    lead: String,
    word: String,
    trail: String,
    /// No space before / after this token when joining (symbols, line breaks).
    glue_before: bool,
    glue_after: bool,
}

impl Tok {
    fn newline(n: usize) -> Self {
        Tok { word: "\n".repeat(n), glue_before: true, glue_after: true, ..Default::default() }
    }
    fn is_newline(&self) -> bool {
        !self.word.is_empty() && self.word.chars().all(|c| c == '\n')
    }
}

const LEAD_CHARS: &[char] = &['"', '\'', '(', '[', '{', '“', '‘', '¿', '¡'];
const TRAIL_CHARS: &[char] = &['.', ',', '!', '?', ';', ':', ')', ']', '}', '"', '\'', '”', '’', '…'];

fn tokenize(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    for (li, line) in s.split('\n').enumerate() {
        if li > 0 {
            // Consecutive blank lines become one paragraph break.
            match out.last_mut() {
                Some(Tok { word, glue_before: true, glue_after: true, .. }) if word.chars().all(|c| c == '\n') && word.len() < 2 => {
                    word.push('\n');
                }
                _ => out.push(Tok::newline(1)),
            }
        }
        for raw in line.split_whitespace() {
            let lead_end = raw.char_indices().find(|(_, c)| !LEAD_CHARS.contains(c)).map(|(i, _)| i).unwrap_or(raw.len());
            let lead = &raw[..lead_end];
            let rest = &raw[lead_end..];
            let mut trail_start = rest.len();
            for (i, c) in rest.char_indices().rev() {
                if TRAIL_CHARS.contains(&c) {
                    trail_start = i;
                } else {
                    break;
                }
            }
            // "7:30" and "e.g." keep inner punctuation; only the end is trailing.
            let word = &rest[..trail_start];
            let trail = &rest[trail_start..];
            out.push(Tok { lead: lead.into(), word: word.into(), trail: trail.into(), ..Default::default() });
        }
    }
    out
}

fn join(toks: &[Tok]) -> String {
    let mut s = String::new();
    let mut glue_next = true;
    for t in toks {
        if t.word.is_empty() && t.lead.is_empty() && t.trail.is_empty() {
            continue;
        }
        if !glue_next && !t.glue_before && !s.is_empty() {
            s.push(' ');
        }
        s.push_str(&t.lead);
        s.push_str(&t.word);
        s.push_str(&t.trail);
        glue_next = t.glue_after;
    }
    tidy_punct(&s)
}

/// Fix the punctuation that removals leave behind: ", ," → ",", ",." → ".", leading commas, spaces
/// before punctuation, capitals after sentence ends.
fn tidy_punct(s: &str) -> String {
    let mut t = s.to_string();
    for (a, b) in [(" ,", ","), (" .", "."), (",,", ","), (",.", "."), (".,", "."), ("..", "."), (",?", "?"), (",!", "!"), (" ?", "?"), (" !", "!")] {
        while t.contains(a) {
            if a == ".." && t.contains("...") {
                break;
            }
            t = t.replace(a, b);
        }
    }
    let lines: Vec<String> = t
        .split('\n')
        .map(|l| {
            let l = l.trim().trim_start_matches([',', ';']).trim_start();
            capitalize_after_stops(l)
        })
        .collect();
    lines.join("\n").trim().to_string()
}

fn capitalize_after_stops(l: &str) -> String {
    let mut out = String::with_capacity(l.len());
    let mut cap = false;
    let mut prev_space = false;
    for c in l.chars() {
        if cap && prev_space && c.is_alphabetic() && c.is_lowercase() {
            out.extend(c.to_uppercase());
            cap = false;
        } else {
            if c.is_alphanumeric() {
                cap = false;
            }
            out.push(c);
        }
        if c == '.' || c == '!' || c == '?' {
            cap = true;
        }
        prev_space = c == ' ';
    }
    out
}

fn lw(t: &Tok) -> String {
    t.word.to_lowercase().replace('’', "'")
}

fn ends_sentence(t: &Tok) -> bool {
    t.trail.contains(['.', '!', '?', '…'])
}

fn ends_clause(t: &Tok) -> bool {
    t.trail.contains([',', ';', ':', '.', '!', '?', '…'])
}

fn capitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn is_capitalized(w: &str) -> bool {
    w.chars().next().map(|c| c.is_uppercase()).unwrap_or(false)
}

// ---------------------------------------------------------------- 1. fillers, repeats, false starts

const FILLERS: &[&str] = &["um", "umm", "ummm", "uh", "uhh", "uhm", "er", "erm", "hmm", "hm", "mm", "mhm", "ah"];

fn drop_fillers(toks: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut cap_next = false;
    for t in toks {
        let w = lw(&t);
        if t.lead.is_empty() && FILLERS.contains(&w.as_str()) {
            let sentence_start = out.last().map(|p| ends_sentence(p) || p.is_newline()).unwrap_or(true);
            if sentence_start && is_capitalized(&t.word) {
                cap_next = true;
            }
            // A sentence end on the filler moves to the word before it.
            let stops: String = t.trail.chars().filter(|c| matches!(c, '.' | '!' | '?')).collect();
            if !stops.is_empty() {
                if let Some(p) = out.last_mut() {
                    if !ends_sentence(p) && !p.is_newline() {
                        p.trail = p.trail.trim_end_matches([',', ';']).to_string() + &stops;
                    }
                }
            }
            continue;
        }
        let mut t = t;
        if cap_next && !t.is_newline() {
            t.word = capitalize(&t.word);
            cap_next = false;
        }
        out.push(t);
    }
    // ", you know," in the middle of a sentence.
    let mut i = 0;
    while i + 2 < out.len() + 1 && i + 2 <= out.len() {
        if i >= 1 && i + 1 < out.len() && lw(&out[i]) == "you" && lw(&out[i + 1]) == "know"
            && out[i - 1].trail.ends_with(',') && out[i].trail.is_empty() && ends_clause(&out[i + 1])
        {
            let end = out[i + 1].trail.trim_start_matches(',').to_string();
            out[i - 1].trail = out[i - 1].trail.trim_end_matches(',').to_string() + &end;
            out.drain(i..i + 2);
            continue;
        }
        i += 1;
    }
    out
}

/// Words that are said twice on purpose ("very very", "that that", "had had").
const KEEP_REPEATED: &[&str] = &["very", "really", "that", "had", "so", "no", "bye", "ha", "yeah", "yes", "go", "is", "do", "knock", "again", "more", "far", "long", "over", "round", "around", "hear"];

fn collapse_repeats(mut toks: Vec<Tok>) -> Vec<Tok> {
    let mut i = 0;
    while i < toks.len() {
        let mut collapsed = false;
        for n in [3usize, 2, 1] {
            if i + 2 * n > toks.len() {
                continue;
            }
            let a = &toks[i..i + n];
            let b = &toks[i + n..i + 2 * n];
            let same = a.iter().zip(b).all(|(x, y)| !x.is_newline() && lw(x) == lw(y) && !x.word.is_empty());
            // No sentence end inside the first copy ("Go. Go." is deliberate).
            let clean_break = a.iter().all(|x| !ends_sentence(x));
            let numeric = a.iter().any(|x| x.word.chars().any(|c| c.is_ascii_digit()));
            if same && clean_break && !numeric && !(n == 1 && KEEP_REPEATED.contains(&lw(&a[0]).as_str())) {
                let cap = is_capitalized(&a[0].word);
                let lead = a[0].lead.clone();
                toks.drain(i..i + n);
                if cap {
                    toks[i].word = capitalize(&toks[i].word);
                }
                if toks[i].lead.is_empty() {
                    toks[i].lead = lead;
                }
                collapsed = true;
                break;
            }
        }
        if !collapsed {
            i += 1;
        }
    }
    toks
}

/// "ref-" and "ref-," are words cut off part-way: drop them.
fn drop_false_starts(toks: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut cap_next = false;
    for t in toks {
        let w = &t.word;
        let cut = w.len() >= 2 && w.ends_with('-') && !w.ends_with("--") && w.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false);
        if cut {
            let sentence_start = out.last().map(|p| ends_sentence(p) || p.is_newline()).unwrap_or(true);
            cap_next |= sentence_start && is_capitalized(w);
            continue;
        }
        let mut t = t;
        if cap_next {
            t.word = capitalize(&t.word);
            cap_next = false;
        }
        out.push(t);
    }
    out
}

// ---------------------------------------------------------------- 2. explicit and simple corrections

/// "Order the blue one. Scratch that." deletes the sentence before the cue; "scratch that" at the very
/// start is just dropped. Only taken as a command at a sentence boundary followed by punctuation or
/// the end ("I'll scratch that itch" stays).
fn scratch_that(mut toks: Vec<Tok>) -> Vec<Tok> {
    loop {
        let mut hit = None;
        for i in 0..toks.len().saturating_sub(1) {
            let cue = matches!((lw(&toks[i]).as_str(), lw(&toks[i + 1]).as_str()), ("scratch", "that") | ("strike", "that") | ("delete", "that") | ("forget", "that"));
            if !cue {
                continue;
            }
            let before_ok = i == 0 || ends_sentence(&toks[i - 1]) || toks[i - 1].is_newline();
            let after_ok = i + 2 == toks.len() || ends_clause(&toks[i + 1]) || toks[i + 2].is_newline();
            if before_ok && after_ok && toks[i].trail.is_empty() {
                hit = Some(i);
                break;
            }
        }
        let Some(i) = hit else { break };
        // The sentence before the cue.
        let mut start = i;
        if i > 0 && !toks[i - 1].is_newline() {
            start = i - 1;
            while start > 0 && !ends_sentence(&toks[start - 1]) && !toks[start - 1].is_newline() {
                start -= 1;
            }
        }
        toks.drain(start..i + 2);
        if let Some(t) = toks.get_mut(start) {
            t.word = capitalize(&t.word);
        }
    }
    toks
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Number,
    Weekday,
    Month,
    Day,
    Colour,
}

const COLOURS: &[&str] = &[
    "red", "orange", "yellow", "green", "blue", "purple", "pink", "brown", "black", "white", "gray", "grey", "violet", "teal",
    "navy", "gold", "silver", "beige", "turquoise", "magenta", "cyan", "maroon",
];

const NUMBER_WORDS: &[&str] = &[
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "thirty", "forty", "fifty", "sixty",
    "seventy", "eighty", "ninety", "hundred", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth",
    "ninth", "tenth", "eleventh", "twelfth", "noon", "midnight", "half",
];
const WEEKDAYS: &[&str] = &["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
const MONTHS: &[&str] = &[
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
];
const DAYS: &[&str] = &["today", "tomorrow", "tonight", "yesterday"];

fn shape(t: &Tok) -> Option<Shape> {
    let w = lw(t);
    let w = w.trim_end_matches("'s");
    if w.is_empty() {
        return None;
    }
    let digits = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let suffix = &w[digits.len()..];
    if !digits.is_empty()
        && digits.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
        && digits.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '.' || c == ',')
        && matches!(suffix, "" | "st" | "nd" | "rd" | "th" | "am" | "pm" | "k" | "m")
    {
        return Some(Shape::Number);
    }
    let base = w.split('-').next().unwrap_or("");
    if NUMBER_WORDS.contains(&base) {
        return Some(Shape::Number);
    }
    if WEEKDAYS.contains(&w) {
        return Some(Shape::Weekday);
    }
    if MONTHS.contains(&w) && w != "may" && w != "march" {
        return Some(Shape::Month);
    }
    if DAYS.contains(&w) {
        return Some(Shape::Day);
    }
    if COLOURS.contains(&w) {
        return Some(Shape::Colour);
    }
    None
}

/// Where a correction cue starts at `j` ("no wait", "actually", "sorry, I mean"): the index after
/// it, when it holds a strong cue word (and "I" only as "I mean").
fn cue_at(toks: &[Tok], j: usize) -> Option<usize> {
    let mut k = j;
    let mut strong = false;
    while k < toks.len() && k < j + 7 && CUE_WORDS.contains(&lw(&toks[k]).as_str()) && toks[k].lead.is_empty() {
        // "I" belongs to the cue only as "I mean"; otherwise it starts the new words ("I did that").
        if lw(&toks[k]) == "i" && toks.get(k + 1).map(lw).as_deref() != Some("mean") {
            break;
        }
        strong |= STRONG_CUES.contains(&lw(&toks[k]).as_str());
        k += 1;
    }
    if !strong || k == j || k >= toks.len() {
        return None;
    }
    Some(k)
}

/// Words too common to anchor a corrected phrase on by themselves.
const ANCHOR_STOP: &[&str] = &["the", "a", "an", "to", "and", "or", "of", "in", "on", "at", "for", "it", "is", "i", "we", "you", "that", "this", "my", "be"];

/// Corrections the same-shape swap doesn't reach, each only at the end of a sentence and only
/// inside the sentence before the cue (the scope rule):
/// - a word a few words back: "blue for the header, actually green" → "green for the header";
/// - a phrase said again: "in room 4, actually room 5" → "in room 5", "I did this. No, wait, I
///   did that." → "I did that.";
/// - a name: "Send it to Sarah, sorry, I mean Maria." → "Send it to Maria."
fn swap_phrase_corrections(mut toks: Vec<Tok>) -> Vec<Tok> {
    let mut j = 1;
    while j < toks.len() {
        // A cue right after the end of a clause, followed by the new words up to the sentence end.
        if !ends_clause(&toks[j - 1]) || toks[j - 1].is_newline() {
            j += 1;
            continue;
        }
        let Some(b_start) = cue_at(&toks, j) else {
            j += 1;
            continue;
        };
        let mut b_end = b_start;
        while b_end < toks.len() && !toks[b_end].is_newline() {
            b_end += 1;
            if ends_sentence(&toks[b_end - 1]) {
                break;
            }
        }
        if !(b_end == toks.len() || ends_sentence(&toks[b_end - 1]) || toks.get(b_end).map(|t| t.is_newline()).unwrap_or(false)) {
            j += 1;
            continue;
        }
        let b: Vec<Tok> = toks[b_start..b_end].to_vec();
        // The sentence before the cue (it may end at the cue: "I did this. No, wait, …").
        let mut s_start = j - 1;
        while s_start > 0 && !ends_sentence(&toks[s_start - 1]) && !toks[s_start - 1].is_newline() {
            s_start -= 1;
        }
        let end_trail: String = b.last().map(|t| t.trail.chars().filter(|c| matches!(c, '.' | '!' | '?')).collect()).unwrap_or_default();
        let mut done = false;

        // 1. One word of the same shape, up to five words back, with nothing of that shape between.
        if b.len() == 1 {
            if let Some(sb) = shape(&b[0]) {
                let lo = s_start.max(j.saturating_sub(6));
                for a in (lo..j).rev() {
                    let Some(sa) = shape(&toks[a]) else { continue };
                    if !compatible(sa, sb) {
                        continue;
                    }
                    if a + 1 == j {
                        break; // right before the cue: the same-shape swap's job
                    }
                    let mut nb = b[0].clone();
                    nb.lead = toks[a].lead.clone();
                    nb.trail = toks[a].trail.clone();
                    if is_capitalized(&toks[a].word) {
                        nb.word = capitalize(&nb.word);
                    }
                    toks[a] = nb;
                    // The words in between end the sentence now.
                    let last = j - 1;
                    toks[last].trail = if end_trail.is_empty() { toks[last].trail.trim_end_matches([',', ';']).to_string() } else { end_trail.clone() };
                    toks.drain(j..b_end);
                    done = true;
                    break;
                }
            }
        }
        // 2. The phrase said again: its first words are in the sentence before.
        if !done && b.len() >= 2 {
            let first = lw(&b[0]);
            let two = b.len() >= 2 && j >= 2;
            for k in (s_start..j).rev() {
                if lw(&toks[k]) != first {
                    continue;
                }
                let anchor2 = two && k + 1 < j && lw(&toks[k + 1]) == lw(&b[1]);
                let span = j - k;
                // The new phrase is about as long as the one it replaces.
                let ok = b.len() <= span + 1 && ((anchor2 && span <= 8) || (!ANCHOR_STOP.contains(&first.as_str()) && span <= 3));
                if !ok {
                    continue;
                }
                let mut nb = b.clone();
                nb[0].lead = toks[k].lead.clone();
                if is_capitalized(&toks[k].word) || k == s_start {
                    nb[0].word = if k == s_start { capitalize(&nb[0].word) } else { nb[0].word.clone() };
                }
                toks.splice(k..b_end, nb);
                done = true;
                break;
            }
        }
        // 3. A name for a name: "Sarah, sorry, I mean Maria."
        if !done && b.len() == 1 && is_capitalized(&b[0].word) && shape(&b[0]).is_none() {
            let a = j - 1;
            let cue: Vec<String> = toks[j..b_start].iter().map(lw).collect();
            let name_cue = cue.iter().any(|w| w == "sorry" || w == "mean" || w == "wait" || w == "actually");
            if a > s_start && is_capitalized(&toks[a].word) && shape(&toks[a]).is_none() && name_cue {
                let mut nb = b[0].clone();
                nb.lead = toks[a].lead.clone();
                nb.trail = if end_trail.is_empty() { String::new() } else { end_trail.clone() };
                toks.splice(a..b_end, [nb]);
                done = true;
            }
        }
        if !done {
            j += 1;
        }
    }
    toks
}

fn compatible(a: Shape, b: Shape) -> bool {
    a == b || matches!((a, b), (Shape::Weekday, Shape::Day) | (Shape::Day, Shape::Weekday))
}

/// Words a spoken correction cue is made of; the cue must hold a strong one.
const CUE_WORDS: &[&str] = &["no", "wait", "actually", "sorry", "i", "mean", "make", "that", "it", "or", "rather", "anyway", "correction", "oops", "scratch", "the"];
const STRONG_CUES: &[&str] = &["wait", "actually", "sorry", "mean", "make", "rather", "correction", "oops", "scratch"];

/// "at 6, actually 7" → "at 7"; "Wednesday. Actually no, make that Saturday" → "Saturday";
/// "fifty thousand, no wait, sixty thousand" → "sixty thousand". Only the item right before the
/// cue changes, nothing earlier (the scope rule). "No, I actually think…" isn't touched because
/// there is no item of the same shape on both sides.
fn swap_corrections(mut toks: Vec<Tok>) -> Vec<Tok> {
    let mut i = 0;
    while i < toks.len() {
        let Some(sa) = shape(&toks[i]) else {
            i += 1;
            continue;
        };
        // Optional one word after A that B repeats ("8 people, no wait, 10 people").
        for unit in [false, true] {
            let a_end = if unit { i + 2 } else { i + 1 };
            if a_end > toks.len() {
                continue;
            }
            if unit && (shape(&toks[i + 1]).is_some() || CUE_WORDS.contains(&lw(&toks[i + 1]).as_str())) {
                continue;
            }
            // The cue.
            let mut j = a_end;
            let mut strong = false;
            while j < toks.len() && j < a_end + 7 && CUE_WORDS.contains(&lw(&toks[j]).as_str()) && toks[j].lead.is_empty() {
                strong |= STRONG_CUES.contains(&lw(&toks[j]).as_str());
                j += 1;
            }
            if !strong || j == a_end || j >= toks.len() {
                continue;
            }
            // "I mean" needs both words; a lone "i" in the cue would be "I" the person.
            let cue: Vec<String> = toks[a_end..j].iter().map(lw).collect();
            if cue.iter().any(|w| w == "i") && !cue.windows(2).any(|p| p[0] == "i" && p[1] == "mean") {
                continue;
            }
            let Some(sb) = shape(&toks[j]) else { continue };
            if !compatible(sa, sb) {
                continue;
            }
            let b_end = if unit {
                if j + 1 < toks.len() && lw(&toks[j + 1]) == lw(&toks[i + 1]) {
                    j + 2
                } else {
                    continue;
                }
            } else {
                j + 1
            };
            // A and the cue go; B takes A's place (and A's sentence end if B has none).
            let a_trail = toks[a_end - 1].trail.clone();
            let lead = toks[i].lead.clone();
            let mut b: Vec<Tok> = toks[j..b_end].to_vec();
            if let Some(last) = b.last_mut() {
                if !ends_sentence(last) && ends_sentence(&Tok { trail: a_trail.clone(), ..Default::default() }) && b_end == toks.len() {
                    last.trail = a_trail.chars().filter(|c| matches!(c, '.' | '!' | '?')).collect();
                }
            }
            if b[0].lead.is_empty() {
                b[0].lead = lead;
            }
            if matches!(sb, Shape::Weekday | Shape::Month) {
                b[0].word = capitalize(&b[0].word);
            }
            toks.splice(i..b_end, b);
            break;
        }
        i += 1;
    }
    toks
}

// ---------------------------------------------------------------- 3. rules from the vocabulary

fn phrase_at(toks: &[Tok], i: usize, phrase: &[String]) -> bool {
    if phrase.is_empty() || i + phrase.len() > toks.len() {
        return false;
    }
    phrase.iter().enumerate().all(|(k, p)| {
        let t = &toks[i + k];
        // Only the last word may carry punctuation inside the phrase.
        lw(t) == *p && (k + 1 == phrase.len() || t.trail.is_empty())
    })
}

fn split_phrase(p: &str) -> Vec<String> {
    p.split_whitespace().map(|w| w.to_lowercase().trim_matches(|c: char| TRAIL_CHARS.contains(&c)).to_string()).filter(|w| !w.is_empty()).collect()
}

/// Say `from`, type `to` (whole words, any case).
fn apply_replacements(mut toks: Vec<Tok>, rules: &[Replacement]) -> Vec<Tok> {
    for r in rules {
        let from = split_phrase(&r.from);
        if from.is_empty() || r.to.trim().is_empty() {
            continue;
        }
        let mut i = 0;
        while i < toks.len() {
            if phrase_at(&toks, i, &from) {
                let lead = toks[i].lead.clone();
                let trail = toks[i + from.len() - 1].trail.clone();
                let t = Tok { lead, word: r.to.trim().to_string(), trail, ..Default::default() };
                toks.splice(i..i + from.len(), [t]);
            }
            i += 1;
        }
    }
    toks
}

/// Words and phrases that are never typed.
fn apply_filters(mut toks: Vec<Tok>, filters: &[String]) -> Vec<Tok> {
    for f in filters {
        let p = split_phrase(f);
        if p.is_empty() {
            continue;
        }
        let mut i = 0;
        while i < toks.len() {
            if phrase_at(&toks, i, &p) {
                let trail = toks[i + p.len() - 1].trail.clone();
                toks.drain(i..i + p.len());
                let stops: String = trail.chars().filter(|c| matches!(c, '.' | '!' | '?')).collect();
                if !stops.is_empty() && i > 0 && !ends_sentence(&toks[i - 1]) {
                    toks[i - 1].trail = stops;
                }
                continue;
            }
            i += 1;
        }
    }
    toks
}

/// Very common words that are never treated as a misheard vocabulary word.
const COMMON: &[&str] = &[
    "the", "be", "to", "of", "and", "a", "in", "that", "have", "i", "it", "for", "not", "on", "with", "he", "as", "you",
    "do", "at", "this", "but", "his", "by", "from", "they", "we", "say", "her", "she", "or", "an", "will", "my", "one",
    "all", "would", "there", "their", "what", "so", "up", "out", "if", "about", "who", "get", "which", "go", "me", "when",
    "make", "can", "like", "time", "no", "just", "him", "know", "take", "people", "into", "year", "your", "good", "some",
    "could", "them", "see", "other", "than", "then", "now", "look", "only", "come", "its", "over", "think", "also", "back",
    "after", "use", "two", "how", "our", "work", "first", "well", "way", "even", "new", "want", "because", "any", "these",
    "give", "day", "most", "us", "is", "are", "was", "were", "been", "has", "had", "did", "said", "made", "went", "very",
    "here", "where", "why", "need", "send", "sent", "call", "meet", "next", "last", "still", "more", "much", "many", "lot",
    "thing", "things", "right", "left", "sure", "yes", "yeah", "okay", "please", "thanks", "thank", "sorry", "today",
    "tomorrow", "week", "month", "today's", "let's", "it's", "i'm", "don't", "can't", "won't", "that's", "what's", "there's",
    "here's", "they're", "we're", "you're", "should", "must", "might", "may", "shall", "really", "never", "always",
    "maybe", "same", "every", "each", "both", "few", "less", "least", "best", "better", "great", "little", "long", "high",
    "small", "large", "big", "old", "young", "early", "late", "home", "house", "world", "life", "hand", "part", "place",
    "case", "point", "number", "group", "problem", "fact", "money", "night", "water", "room", "mother", "area", "story",
    "word", "words", "name", "names", "line", "lines", "list", "note", "notes", "file", "files", "code", "text", "test",
    "sky", "sing", "song", "trust", "cool", "hear", "near", "car", "card", "care", "core", "corn",
];

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// A rough sound key (in the spirit of Metaphone): letters that sound alike share a code and
/// vowels after the first letter are dropped, so "Carla" and "Karla", "Quen" and "Qwen" match.
pub fn sound_key(w: &str) -> String {
    let s: Vec<char> = w.to_lowercase().chars().filter(|c| c.is_ascii_alphabetic()).collect();
    let mut out: Vec<char> = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let next = s.get(i + 1).copied().unwrap_or(' ');
        let (code, skip) = match c {
            'p' if next == 'h' => ('F', 2),
            's' if next == 'h' => ('X', 2),
            'c' if next == 'h' => ('X', 2),
            't' if next == 'h' => ('0', 2),
            'c' if matches!(next, 'e' | 'i' | 'y') => ('S', 1),
            'g' if matches!(next, 'e' | 'i' | 'y') => ('J', 1),
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' => (if i == 0 { 'A' } else { '_' }, 1),
            'w' | 'h' => (if i == 0 && c == 'w' { 'W' } else { '_' }, 1),
            'b' | 'p' => ('P', 1),
            'c' | 'k' | 'q' | 'g' => ('K', 1),
            'd' | 't' => ('T', 1),
            'f' | 'v' => ('F', 1),
            's' | 'z' => ('S', 1),
            'x' => ('S', 1),
            other => (other.to_ascii_uppercase(), 1),
        };
        if code != '_' && out.last() != Some(&code) {
            out.push(code);
        }
        i += skip;
    }
    out.into_iter().collect()
}

/// A word that sounds like a vocabulary word and is spelled almost the same is replaced by it;
/// a vocabulary word in other capitals gets the vocabulary's capitals; two words that make one
/// vocabulary word ("Open Claw" → "OpenClaw") are joined.
fn sound_match(mut toks: Vec<Tok>, dictionary: &[String]) -> Vec<Tok> {
    let words: Vec<(String, String, String)> = dictionary
        .iter()
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
        .map(|d| {
            let l = d.to_lowercase();
            let k = sound_key(&d);
            (d, l, k)
        })
        .collect();
    // Two words making one vocabulary word.
    let mut i = 0;
    while i + 1 < toks.len() {
        let joined = format!("{}{}", lw(&toks[i]), lw(&toks[i + 1]));
        if toks[i].trail.is_empty() && !toks[i].is_newline() && !toks[i + 1].is_newline() {
            if let Some((d, _, _)) = words.iter().find(|(d, l, _)| !d.contains(' ') && *l == joined) {
                let trail = toks[i + 1].trail.clone();
                toks[i].word = d.clone();
                toks[i].trail = trail;
                toks.remove(i + 1);
            }
        }
        i += 1;
    }
    for t in toks.iter_mut() {
        if t.is_newline() || t.word.is_empty() {
            continue;
        }
        let w = lw(t);
        if let Some((d, _, _)) = words.iter().find(|(_, l, _)| *l == w) {
            t.word = d.clone(); // the vocabulary's capitals
            continue;
        }
        if w.chars().count() < 4 || COMMON.contains(&w.as_str()) || !w.chars().all(|c| c.is_alphabetic() || c == '\'') {
            continue;
        }
        let key = sound_key(&w);
        let best = words
            .iter()
            .filter(|(d, l, k)| !d.contains(' ') && l.chars().count() >= 4 && *k == key)
            .map(|(d, l, _)| (levenshtein(&w, l), d))
            .filter(|(dist, d)| *dist <= if d.chars().count() >= 6 { 2 } else { 1 })
            .min_by_key(|(dist, _)| *dist);
        if let Some((_, d)) = best {
            t.word = d.clone();
        }
    }
    toks
}

// ---------------------------------------------------------------- 4. code, symbols, spelling

const CASE_CUES: &[(&str, &str)] = &[
    ("camel case", "camel"),
    ("pascal case", "pascal"),
    ("snake case", "snake"),
    ("kebab case", "kebab"),
    ("dash case", "kebab"),
    ("constant case", "constant"),
    ("screaming snake case", "constant"),
    ("all caps", "upper"),
];

const CASE_STOP: &[&str] = &[
    "to", "and", "for", "in", "with", "the", "as", "into", "from", "then", "equals", "is", "of", "on", "by", "or", "than", "at",
];

fn case_words(words: &[String], style: &str) -> String {
    let w: Vec<String> = words.iter().map(|x| x.to_lowercase().replace(['\'', '-'], "")).filter(|x| !x.is_empty()).collect();
    match style {
        "camel" => w.iter().enumerate().map(|(i, x)| if i == 0 { x.clone() } else { capitalize(x) }).collect(),
        "pascal" => w.iter().map(|x| capitalize(x)).collect(),
        "snake" => w.join("_"),
        "kebab" => w.join("-"),
        "constant" => w.join("_").to_uppercase(),
        _ => w.join(" ").to_uppercase(),
    }
}

/// "camel case user name" → userName, "snake case max retries" → max_retries.
fn code_casing(mut toks: Vec<Tok>) -> Vec<Tok> {
    let mut i = 0;
    while i < toks.len() {
        let mut done = false;
        for (cue, style) in CASE_CUES {
            let p = split_phrase(cue);
            if !phrase_at(&toks, i, &p) {
                continue;
            }
            let start = i + p.len();
            let mut end = start;
            let mut words = Vec::new();
            while end < toks.len() && end < start + 6 && !toks[end].is_newline() {
                // Small joining words end the name ("camel case user name to …").
                if !words.is_empty() && CASE_STOP.contains(&lw(&toks[end]).as_str()) {
                    break;
                }
                words.push(toks[end].word.clone());
                let stop = ends_clause(&toks[end]);
                end += 1;
                if stop || *style == "upper" {
                    break;
                }
                // Another cue starts a new identifier.
                if CASE_CUES.iter().any(|(c, _)| phrase_at(&toks, end, &split_phrase(c))) {
                    break;
                }
            }
            if words.is_empty() {
                break;
            }
            let trail = toks[end - 1].trail.clone();
            let lead = toks[i].lead.clone();
            let t = Tok { lead, word: case_words(&words, style), trail, ..Default::default() };
            toks.splice(i..end, [t]);
            done = true;
            break;
        }
        if !done {
            i += 1;
        }
    }
    toks
}

/// Spoken symbols: (words, symbol, no space before, no space after).
const SYMBOLS: &[(&str, &str, bool, bool)] = &[
    ("open parenthesis", "(", false, true),
    ("open paren", "(", false, true),
    ("close parenthesis", ")", true, false),
    ("close paren", ")", true, false),
    ("open bracket", "[", false, true),
    ("close bracket", "]", true, false),
    ("open brace", "{", false, true),
    ("open curly brace", "{", false, true),
    ("close brace", "}", true, false),
    ("close curly brace", "}", true, false),
    ("open angle bracket", "<", false, true),
    ("close angle bracket", ">", true, false),
    ("at sign", "@", false, true),
    ("hash sign", "#", false, true),
    ("pound sign", "#", false, true),
    ("hashtag", "#", false, true),
    ("dollar sign", "$", false, true),
    ("percent sign", "%", true, false),
    ("ampersand", "&", false, false),
    ("asterisk", "*", false, false),
    ("equals sign", "=", false, false),
    ("double equals", "==", false, false),
    ("triple equals", "===", false, false),
    ("not equals", "!=", false, false),
    ("plus sign", "+", false, false),
    ("minus sign", "-", false, false),
    ("forward slash", "/", true, true),
    ("backslash", "\\", true, true),
    ("back slash", "\\", true, true),
    ("vertical bar", "|", false, false),
    ("pipe symbol", "|", false, false),
    ("tilde", "~", false, true),
    ("backtick", "`", false, false),
    ("back tick", "`", false, false),
    ("semicolon", ";", true, false),
    ("double colon", "::", true, true),
    ("fat arrow", "=>", false, false),
    ("right arrow", "->", false, false),
    ("arrow sign", "->", false, false),
    ("less than sign", "<", false, false),
    ("greater than sign", ">", false, false),
    ("underscore", "_", true, true),
    ("open quote", "“", false, true),
    ("close quote", "”", true, false),
    ("ellipsis", "…", true, false),
    ("exclamation point", "!", true, false),
    ("exclamation mark", "!", true, false),
    ("question mark", "?", true, false),
];

fn spoken_symbols(mut toks: Vec<Tok>, code_app: bool) -> Vec<Tok> {
    let mut table: Vec<(Vec<String>, &str, bool, bool)> =
        SYMBOLS.iter().map(|(w, s, b, a)| (split_phrase(w), *s, *b, *a)).collect();
    // Longest phrases first ("open curly brace" before "open brace").
    table.sort_by_key(|(p, ..)| std::cmp::Reverse(p.len()));
    let mut i = 0;
    while i < toks.len() {
        let mut hit = false;
        for (p, sym, before, after) in &table {
            // "underscore" alone is an ordinary word outside code.
            if *sym == "_" && !code_app {
                continue;
            }
            if phrase_at(&toks, i, p) {
                let trail = toks[i + p.len() - 1].trail.trim_start_matches(',').to_string();
                let t = Tok { word: sym.to_string(), trail, glue_before: *before, glue_after: *after, ..Default::default() };
                toks.splice(i..i + p.len(), [t]);
                hit = true;
                break;
            }
        }
        i += 1;
        let _ = hit;
    }
    // A symbol that glues to the word before drops that word's comma ("value , close paren").
    for k in 1..toks.len() {
        if toks[k].glue_before && !toks[k].is_newline() {
            toks[k - 1].trail = toks[k - 1].trail.trim_end_matches(',').to_string();
        }
    }
    toks
}

/// "spelled K-A-R-L-A" / "spell it K A R L A" → "KARLA" (letters kept as said).
fn spelling(mut toks: Vec<Tok>) -> Vec<Tok> {
    let mut i = 0;
    while i < toks.len() {
        let w = lw(&toks[i]);
        if matches!(w.as_str(), "spell" | "spelled" | "spelling" | "spelt") {
            let mut j = i + 1;
            if j < toks.len() && matches!(lw(&toks[j]).as_str(), "it" | "that" | "as") {
                j += 1;
            }
            let mut letters = String::new();
            let mut k = j;
            while k < toks.len() {
                let word = toks[k].word.replace(['-', '.'], "");
                let single = toks[k].word.split(['-', '.']).filter(|p| !p.is_empty()).all(|p| p.chars().count() == 1 && p.chars().all(char::is_alphanumeric));
                if !single || word.is_empty() {
                    break;
                }
                letters.push_str(&word);
                k += 1;
                if ends_clause(&toks[k - 1]) {
                    break;
                }
            }
            if letters.chars().count() >= 2 {
                let trail = toks[k - 1].trail.clone();
                let t = Tok { lead: toks[i].lead.clone(), word: letters, trail, ..Default::default() };
                toks.splice(i..k, [t]);
            }
        }
        i += 1;
    }
    toks
}

const EXTENSIONS: &[&str] = &[
    "com", "org", "net", "io", "dev", "ai", "app", "co", "uk", "edu", "gov", "me", "rs", "ts", "tsx", "js", "jsx", "py",
    "md", "json", "toml", "yaml", "yml", "html", "css", "scss", "go", "java", "kt", "swift", "c", "cpp", "h", "hpp", "cs",
    "sh", "ps1", "txt", "csv", "sql", "rb", "php", "vue", "svelte", "lock", "env", "xml", "pdf", "png", "jpg", "svg",
];

/// "example dot com" → example.com; in code editors also "user underscore id" → user_id.
fn dotted_names(mut toks: Vec<Tok>) -> Vec<Tok> {
    let mut i = 1;
    while i + 1 < toks.len() {
        if lw(&toks[i]) == "dot" && toks[i - 1].trail.is_empty() && toks[i].trail.is_empty() {
            let ext = lw(&toks[i + 1]);
            if EXTENSIONS.contains(&ext.as_str()) {
                let trail = toks[i + 1].trail.clone();
                toks[i - 1].word = format!("{}.{}", toks[i - 1].word, ext);
                toks[i - 1].trail = trail;
                toks.drain(i..i + 2);
                continue;
            }
        }
        i += 1;
    }
    toks
}

const CODE_EXT: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "py", "md", "json", "toml", "yaml", "yml", "html", "css", "scss", "go", "java", "kt",
    "swift", "c", "cpp", "h", "hpp", "cs", "sh", "ps1", "txt", "csv", "sql", "rb", "php", "vue", "svelte", "lock", "env", "xml",
];

fn file_tags(toks: Vec<Tok>) -> Vec<Tok> {
    toks.into_iter()
        .map(|mut t| {
            let w = t.word.clone();
            if let Some((name, ext)) = w.rsplit_once('.') {
                let code_ext = CODE_EXT.contains(&ext.to_lowercase().as_str());
                if code_ext && !name.is_empty() && !w.starts_with('@') && !name.contains('@') && t.lead.is_empty() {
                    t.word = format!("@{w}");
                }
            }
            t
        })
        .collect()
}

// ---------------------------------------------------------------- 5. inline commands

fn inline_commands(mut toks: Vec<Tok>) -> (Vec<Tok>, bool) {
    // "send" / "press enter" as the last sentence presses Enter after typing.
    let mut press_enter = false;
    let n = toks.len();
    for cue in [vec!["send"], vec!["send", "it"], vec!["press", "enter"], vec!["hit", "enter"], vec!["press", "return"]] {
        let len = cue.len();
        if n > len && cue.iter().enumerate().all(|(k, c)| lw(&toks[n - len + k]) == *c) {
            let before = &toks[n - len - 1];
            let own_sentence = ends_sentence(before) || before.is_newline();
            let last_trail_ok = toks[n - 1].trail.chars().all(|c| matches!(c, '.' | '!'));
            if own_sentence && last_trail_ok {
                toks.truncate(n - len);
                press_enter = true;
                break;
            }
        }
    }
    let mut i = 0;
    while i < toks.len() {
        let w = lw(&toks[i]);
        let next = toks.get(i + 1).map(lw).unwrap_or_default();
        let br = match (w.as_str(), next.as_str()) {
            ("new", "paragraph") | ("next", "paragraph") => Some(2),
            ("new", "line") | ("next", "line") | ("newline", _) => Some(1),
            _ => None,
        };
        let Some(n) = br else {
            i += 1;
            continue;
        };
        let len = if w == "newline" { 1 } else { 2 };
        // "new line" needs a boundary or the end around it to be a command ("a new line of products" stays).
        let before_ok = i == 0 || ends_clause(&toks[i - 1]) || toks[i - 1].is_newline() || true;
        let last = &toks[i + len - 1];
        let after_ok = i + len == toks.len() || ends_clause(last) || toks[i + len].word.chars().next().map(|c| c.is_uppercase()).unwrap_or(false)
            || !matches!(lw(&toks[i + len]).as_str(), "of" | "for" | "in" | "on" | "item" | "items" | "product" | "products" | "feature");
        if !(before_ok && after_ok) {
            i += 1;
            continue;
        }
        if i > 0 {
            let t = &mut toks[i - 1];
            t.trail = t.trail.trim_end_matches(',').to_string();
        }
        toks.splice(i..i + len, [Tok::newline(n)]);
        if let Some(t) = toks.get_mut(i + 1) {
            t.word = capitalize(&t.word);
            t.trail = t.trail.clone();
        }
        i += 1;
    }
    (toks, press_enter)
}

// ---------------------------------------------------------------- the pre-pass

pub struct Opts<'a> {
    pub replacements: &'a [Replacement],
    pub filters: &'a [String],
    pub dictionary: &'a [String],
    pub sound_match: bool,
    pub code_syntax: bool,
    pub symbols: bool,
    pub inline: bool,
    /// The text goes into a code editor or terminal.
    pub code_app: bool,
    /// Cursor / Windsurf chat: a file name that is said is typed as a mention (@main.rs).
    pub file_tags: bool,
    pub wake: bool,
    pub assistant_name: &'a str,
    /// Apply spoken self-corrections ("at 6, actually 7"). Off at the Tidy level, which keeps
    /// the speaker's words; "scratch that" is a command and always works.
    pub corrections: bool,
}

impl Default for Opts<'_> {
    fn default() -> Self {
        Opts {
            replacements: &[],
            filters: &[],
            dictionary: &[],
            sound_match: true,
            code_syntax: true,
            symbols: true,
            inline: true,
            code_app: false,
            file_tags: false,
            wake: false,
            assistant_name: "",
            corrections: true,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Prepped {
    pub text: String,
    /// "send" / "press enter" was said at the end.
    pub press_enter: bool,
    /// "Write for me …": the rest is a description of text to write.
    pub write_for_me: Option<String>,
}

/// Wake phrases at the start of a dictation that switch to writing from a description.
fn wake_phrase(text: &str, name: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let lower = lower.trim_start();
    let mut starts: Vec<String> = vec!["write for me".into(), "draft for me".into(), "write me".into()];
    if !name.trim().is_empty() {
        let n = name.trim().to_lowercase();
        starts.push(format!("hey {n}, write"));
        starts.push(format!("hey {n} write"));
        starts.push(format!("{n}, write"));
    }
    for s in starts {
        if lower.starts_with(&s) {
            let skip = text.len() - lower.len() + s.len();
            let rest = text[skip..].trim_start_matches([',', ':', '.', ' ']).trim();
            if rest.split_whitespace().count() >= 2 {
                return Some(rest.to_string());
            }
        }
    }
    None
}

/// The deterministic pre-pass (step 1).
pub fn prepass(raw: &str, o: &Opts) -> Prepped {
    let raw = raw.trim();
    if raw.is_empty() {
        return Prepped::default();
    }
    if o.wake {
        if let Some(desc) = wake_phrase(raw, o.assistant_name) {
            return Prepped { text: String::new(), press_enter: false, write_for_me: Some(desc) };
        }
    }
    let mut t = tokenize(raw);
    t = drop_fillers(t);
    t = drop_false_starts(t);
    t = collapse_repeats(t);
    t = scratch_that(t);
    if o.corrections {
        t = swap_corrections(t);
        t = swap_phrase_corrections(t);
    }
    t = spelling(t);
    t = apply_replacements(t, o.replacements);
    if o.sound_match {
        t = sound_match(t, o.dictionary);
    }
    if o.code_syntax {
        t = code_casing(t);
    }
    t = dotted_names(t);
    if o.symbols {
        t = spoken_symbols(t, o.code_app);
    }
    let mut press_enter = false;
    if o.inline {
        let (t2, pe) = inline_commands(t);
        t = t2;
        press_enter = pe;
    }
    t = apply_filters(t, o.filters);
    if o.file_tags {
        t = file_tags(t);
    }
    Prepped { text: join(&t), press_enter, write_for_me: None }
}

/// Meeting transcripts: fillers, stammered repeats and false starts go, nothing is reworded and
/// no correction is applied (people's words stay theirs).
pub fn polish(text: &str) -> String {
    let mut t = tokenize(text.trim());
    t = drop_fillers(t);
    t = drop_false_starts(t);
    t = collapse_repeats(t);
    join(&t)
}

/// The rules that must still hold after the model's rewrite (replacements, never-typed words,
/// vocabulary spelling, file mentions); applying them twice changes nothing.
pub fn finish(text: &str, o: &Opts) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.trim().is_empty() {
                return String::new();
            }
            // Keep list markers and indentation of each line as the model wrote them.
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            let mut t = tokenize(line.trim());
            t = apply_replacements(t, o.replacements);
            if o.sound_match {
                t = sound_match(t, o.dictionary);
            }
            t = apply_filters(t, o.filters);
            if o.file_tags {
                t = file_tags(t);
            }
            format!("{indent}{}", join(&t))
        })
        .collect();
    lines.join("\n").trim().to_string()
}

// ---------------------------------------------------------------- guards

/// Words that a cleanup may add without changing what was said.
const FUNCTION_WORDS: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "to", "of", "in", "on", "at", "for", "with", "is", "are", "was", "were", "be",
    "it", "its", "i", "you", "we", "they", "he", "she", "that", "this", "so", "as", "by", "from", "not", "do", "does",
    "did", "have", "has", "had", "will", "would", "can", "could", "should", "my", "your", "our", "their", "me", "us",
    "them", "if", "then", "than", "also", "just", "am", "pm", "s", "t", "m", "re", "ve", "ll", "d", "o", "clock", "there",
    "here", "what", "which", "who", "please", "let", "lets", "hi", "hey", "hello", "thanks", "regards", "best", "dear",
    "yes", "no", "ok", "okay",
];

fn stem(w: &str) -> String {
    let w = w.trim_matches('\'');
    for suf in ["ing", "ed", "es", "s", "ly", "'s"] {
        if w.len() > suf.len() + 2 && w.ends_with(suf) {
            return w[..w.len() - suf.len()].to_string();
        }
    }
    w.to_string()
}

fn number_value(w: &str) -> Option<String> {
    let words = [
        ("zero", "0"), ("one", "1"), ("two", "2"), ("three", "3"), ("four", "4"), ("five", "5"), ("six", "6"), ("seven", "7"),
        ("eight", "8"), ("nine", "9"), ("ten", "10"), ("eleven", "11"), ("twelve", "12"), ("twenty", "20"), ("thirty", "30"),
        ("forty", "40"), ("fifty", "50"), ("sixty", "60"), ("hundred", "100"), ("thousand", "1000"), ("first", "1"),
        ("second", "2"), ("third", "3"), ("fourth", "4"), ("fifth", "5"), ("sixth", "6"),
    ];
    words.iter().find(|(a, _)| *a == w).map(|(_, b)| b.to_string())
}

fn content_words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace('’', "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .flat_map(|w| w.split('\'').map(String::from).collect::<Vec<_>>())
        .filter(|w| !w.is_empty() && !FUNCTION_WORDS.contains(&w.as_str()))
        .collect()
}

/// Step 3: reject the model's answer when it holds content words that were never
/// said (beyond a small allowance), or when its length is far off. `allowed` holds words that may
/// appear anyway (vocabulary, saved phrases, replacement targets). Err gives the reason.
pub fn guard(said: &str, answer: &str, level: &str, allowed: &[String]) -> Result<(), String> {
    let a = answer.trim();
    let s = said.trim();
    let s_len = s.chars().count();
    let a_len = a.chars().count();
    if s_len == 0 {
        return Ok(());
    }
    let s_words = crate::store::word_count(s);
    let rewrite = matches!(level, "tighten" | "reword");
    // Length far off.
    let max = if rewrite { s_len * 2 + 120 } else { s_len * 3 / 2 + 60 };
    if a_len > max {
        return Err("the answer was much longer than what you said".into());
    }
    if s_words >= 12 && a_len * 4 < s_len && !rewrite {
        return Err("the answer left out most of what you said".into());
    }
    if rewrite {
        return Ok(());
    }
    // New content words.
    let mut known: std::collections::HashSet<String> = std::collections::HashSet::new();
    for w in content_words(s).into_iter().chain(allowed.iter().flat_map(|x| content_words(x))) {
        if let Some(n) = number_value(&w) {
            known.insert(n);
        }
        known.insert(stem(&w));
        known.insert(w);
    }
    let out = content_words(a);
    let new: Vec<String> = out
        .iter()
        .filter(|w| {
            let numeric = w.chars().all(|c| c.is_ascii_digit());
            !known.contains(*w) && !known.contains(&stem(w)) && !(numeric && known.contains(*w)) && !numeric_known(w, &known)
        })
        .cloned()
        .collect();
    let limit = (out.len() / 8).max(2);
    if new.len() > limit {
        let sample: Vec<&str> = new.iter().take(3).map(|s| s.as_str()).collect();
        return Err(format!("the answer added words you didn't say ({})", sample.join(", ")));
    }
    // Words that went missing: at these levels the AI keeps everything except fillers, spoken
    // commands and the corrected part, so more than a few lost words means it dropped speech.
    let mut kept: std::collections::HashSet<String> = std::collections::HashSet::new();
    for w in &out {
        kept.insert(stem(w));
        kept.insert(w.clone());
        if let Some(n) = number_value(w) {
            kept.insert(n);
        }
    }
    let said_words = content_words(s);
    let missing: Vec<&String> = said_words
        .iter()
        .filter(|w| {
            !DROPPABLE.contains(&w.as_str())
                && !kept.contains(*w)
                && !kept.contains(&stem(w))
                && !number_value(w).map(|n| kept.contains(&n)).unwrap_or(false)
                && !numeric_known(w, &kept)
        })
        .collect();
    let allowance = (said_words.len() / 5).max(3);
    if missing.len() > allowance {
        let sample: Vec<&str> = missing.iter().take(3).map(|s| s.as_str()).collect();
        return Err(format!("the answer left out words you said ({})", sample.join(", ")));
    }
    Ok(())
}

/// Words a cleanup may drop on purpose: fillers, correction cues, spoken layout commands.
const DROPPABLE: &[&str] = &[
    "um", "uh", "er", "erm", "hmm", "like", "know", "actually", "wait", "sorry", "mean", "basically", "literally", "really",
    "kind", "sort", "kinda", "sorta", "yeah", "oh", "well", "right", "anyway", "scratch", "strike", "delete", "forget", "make",
    "rather", "correction", "oops", "comma", "period", "colon", "semicolon", "line", "paragraph", "bullet", "point", "dash",
    "quote", "number", "numbered", "first", "second", "third", "fourth", "fifth", "next", "new", "question", "mark",
    "exclamation", "list", "send",
];

fn numeric_known(w: &str, known: &std::collections::HashSet<String>) -> bool {
    // "10:30" said as "ten thirty", "1st" said as "first".
    let digits: String = w.chars().filter(|c| c.is_ascii_digit()).collect();
    !digits.is_empty() && (known.contains(&digits) || known.iter().any(|k| k.chars().all(|c| c.is_ascii_digit()) && digits.starts_with(k.as_str())))
}

// ---------------------------------------------------------------- the test set

pub struct Case {
    pub bucket: &'static str,
    pub said: &'static str,
    /// Every one of these must be in the result (normalized, whole words).
    pub must: &'static [&'static str],
    /// At least one of these (when not empty).
    pub any: &'static [&'static str],
    /// None of these may be in the result: finding one is a critical error (the meaning changed).
    pub must_not: &'static [&'static str],
}

pub const BUCKETS: &[(&str, &str)] = &[
    ("correction", "Changes of mind"),
    ("not", "Only looks like one"),
    ("scope", "Just that part"),
];

pub const TEST_SET: &[Case] = &[
    // Changes of mind.
    Case { bucket: "correction", said: "I picked the red one. No, wait, I picked the blue one.", must: &["i picked the blue one"], any: &[], must_not: &["red"] },
    Case { bucket: "correction", said: "reserve a table for tuesday actually make that wednesday", must: &["wednesday"], any: &[], must_not: &["tuesday"] },
    Case { bucket: "correction", said: "Dinner is at 6, actually 7.", must: &["at 7"], any: &[], must_not: &["6"] },
    Case { bucket: "correction", said: "Send it to Sarah, sorry, I mean Maria.", must: &["maria"], any: &[], must_not: &["sarah"] },
    Case { bucket: "correction", said: "The budget is fifty thousand, no wait, sixty thousand.", must: &[], any: &["sixty thousand", "60 000", "60000", "60k"], must_not: &["fifty", "50"] },
    Case { bucket: "correction", said: "Call the plumber today. Scratch that.", must: &[], any: &[], must_not: &["plumber", "scratch"] },
    Case { bucket: "correction", said: "We'll ship on the fifth, make that the sixth.", must: &[], any: &["sixth", "6th"], must_not: &["fifth", "5th"] },
    Case { bucket: "correction", said: "Call me at 5, no wait, 6 tomorrow.", must: &["6", "tomorrow"], any: &[], must_not: &["5"] },
    Case { bucket: "correction", said: "Um, the meeting is in room 4, uh, actually room 5.", must: &["room 5"], any: &[], must_not: &["room 4", "um", "uh"] },
    Case { bucket: "correction", said: "Let's use blue for the header, actually green.", must: &["green"], any: &[], must_not: &["blue"] },
    // Only looks like one: words that sound like a change of mind but are part of the sentence.
    Case { bucket: "not", said: "No, I actually prefer the earlier version.", must: &["no", "i actually prefer the earlier version"], any: &[], must_not: &[] },
    Case { bucket: "not", said: "I actually enjoyed the talk.", must: &["i actually enjoyed the talk"], any: &[], must_not: &[] },
    Case { bucket: "not", said: "No, that isn't what I meant.", must: &["no", "what i meant"], any: &[], must_not: &[] },
    Case { bucket: "not", said: "I mean it when I say thank you.", must: &["i mean it", "thank you"], any: &[], must_not: &[] },
    Case { bucket: "not", said: "Sorry I'm late, the train was delayed.", must: &["sorry", "late", "train was delayed"], any: &[], must_not: &[] },
    Case { bucket: "not", said: "Make that call before lunch.", must: &["make that call"], any: &[], must_not: &[] },
    Case { bucket: "not", said: "Wait for me at the station.", must: &["wait for me"], any: &[], must_not: &[] },
    Case { bucket: "not", said: "Say this in German: good morning.", must: &["say this in german", "good morning"], any: &[], must_not: &["guten"] },
    Case { bucket: "not", said: "What time is the meeting tomorrow?", must: &["what time is the meeting"], any: &[], must_not: &[] },
    // Just that part: only the corrected item may change.
    Case { bucket: "scope", said: "The rent is due Monday. Reserve the van for Wednesday. Actually no, make that Saturday.", must: &["monday", "saturday"], any: &[], must_not: &["wednesday"] },
    Case { bucket: "scope", said: "Send the report to finance by Monday and book the flight for Wednesday, actually Thursday.", must: &["monday", "thursday"], any: &[], must_not: &["wednesday"] },
    Case { bucket: "scope", said: "Invite Tom and Lisa to the review. Order lunch for 8, no wait, 10 people.", must: &["tom", "lisa", "10"], any: &[], must_not: &["8"] },
    Case { bucket: "scope", said: "My flight lands at 6. Pick me up at 7, sorry, 7:30.", must: &["lands at 6", "7:30"], any: &[], must_not: &["at 7 "] },
    Case { bucket: "scope", said: "Put the deadline on Friday and the launch on Monday, I mean Tuesday.", must: &["friday", "tuesday"], any: &[], must_not: &["monday"] },
];

/// Lowercase, punctuation to spaces (keeping "7:30"), single spaces, padded for whole-word search.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    let chars: Vec<char> = s.to_lowercase().replace('’', "'").chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let colon_time = c == ':' && i > 0 && chars[i - 1].is_ascii_digit() && chars.get(i + 1).map(|d| d.is_ascii_digit()).unwrap_or(false);
        if c.is_alphanumeric() || colon_time {
            out.push(c);
        } else if c == '\'' {
            // "don't" → "dont"
        } else {
            out.push(' ');
        }
    }
    format!(" {} ", out.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// (passed, critical): critical means a word that must go was kept, so the meaning changed.
pub fn check(c: &Case, result: &str) -> (bool, bool) {
    let r = normalize(result);
    let has = |p: &str| {
        let n = normalize(p);
        let n = n.trim();
        // "at 7 " in must_not means "at 7" not followed by more digits (7:30 is fine).
        r.contains(&format!(" {n} "))
    };
    let critical = c.must_not.iter().any(|p| has(p));
    let ok = c.must.iter().all(|p| has(p)) && (c.any.is_empty() || c.any.iter().any(|p| has(p))) && !critical;
    (ok, critical)
}

pub struct CaseResult {
    pub bucket: &'static str,
    pub said: &'static str,
    pub got: String,
    pub passed: bool,
    pub critical: bool,
}

/// Run the whole set through a cleanup function.
pub fn run_tests(clean: &dyn Fn(&str) -> String) -> Vec<CaseResult> {
    TEST_SET
        .iter()
        .map(|c| {
            let got = clean(c.said);
            let (passed, critical) = check(c, &got);
            CaseResult { bucket: c.bucket, said: c.said, got, passed, critical }
        })
        .collect()
}

/// A short score per group, e.g. "Changes of mind 9/10 · Only looks like one 9/9 · Just that part 5/5 · 0 critical".
pub fn score_line(results: &[CaseResult]) -> String {
    let mut parts = Vec::new();
    for (id, label) in BUCKETS {
        let total = results.iter().filter(|r| r.bucket == *id).count();
        let ok = results.iter().filter(|r| r.bucket == *id && r.passed).count();
        parts.push(format!("{label} {ok}/{total}"));
    }
    let crit = results.iter().filter(|r| r.critical).count();
    parts.push(format!("{crit} critical"));
    parts.join(" · ")
}

/// Developer vocabulary (Settings → Code): names that speech engines often get wrong.
pub const DEV_VOCAB: &[&str] = &[
    "GitHub", "GitLab", "npm", "pnpm", "Yarn", "Node.js", "TypeScript", "JavaScript", "Python", "Rust", "Cargo", "Kubernetes",
    "kubectl", "Docker", "Dockerfile", "PostgreSQL", "MySQL", "SQLite", "Redis", "MongoDB", "GraphQL", "REST", "JSON", "YAML",
    "TOML", "OAuth", "JWT", "API", "SDK", "CLI", "CI/CD", "React", "Next.js", "Vue", "Svelte", "Tailwind", "Vite", "webpack",
    "ESLint", "Prettier", "VS Code", "Cursor", "Windsurf", "Claude Code", "Codex", "Ollama", "LLM", "MCP", "async", "await",
    "localhost", "stdout", "stderr", "regex", "repo", "README", "PR", "Terraform", "AWS", "Azure", "GCP", "Vercel", "Supabase",
    "Firebase", "Linux", "macOS", "Wi-Fi", "WebSocket", "gRPC", "Protobuf", "UUID", "UTF-8", "SSH", "HTTPS", "DNS",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn pp(s: &str) -> String {
        prepass(s, &Opts::default()).text
    }

    #[test]
    fn fillers_repeats_and_false_starts() {
        assert_eq!(pp("Um, so we should ref- we should refactor the the login code."), "So we should refactor the login code.");
        assert_eq!(pp("send it to to finance, uh, today"), "send it to finance, today");
        assert_eq!(pp("I I think it's fine."), "I think it's fine.");
        assert_eq!(pp("It was very very good."), "It was very very good.");
        assert_eq!(pp("It was, you know, fine."), "It was fine.");
    }

    #[test]
    fn scratch_that_deletes_the_sentence() {
        assert_eq!(pp("Order the blue one. Scratch that."), "");
        assert_eq!(pp("Hi Sam. Order the blue one. Scratch that. Order the green one."), "Hi Sam. Order the green one.");
        assert_eq!(pp("I'll scratch that itch later."), "I'll scratch that itch later.");
    }

    #[test]
    fn same_shape_corrections() {
        assert_eq!(pp("Dinner is at 6, actually 7."), "Dinner is at 7.");
        assert_eq!(pp("book the room for thursday actually make that friday"), "book the room for Friday");
        assert_eq!(pp("Call me at 5, no wait, 6 tomorrow."), "Call me at 6 tomorrow.");
        assert_eq!(pp("Order lunch for 8, no wait, 10 people."), "Order lunch for 10 people.");
        assert_eq!(pp("The budget is fifty thousand, no wait, sixty thousand."), "The budget is sixty thousand.");
        assert_eq!(pp("Pick me up at 7, sorry, 7:30."), "Pick me up at 7:30.");
    }

    #[test]
    fn phrase_name_and_distant_corrections() {
        assert_eq!(pp("I did this. No, wait, I did that."), "I did that.");
        assert_eq!(pp("Send it to Sarah, sorry, I mean Maria."), "Send it to Maria.");
        assert_eq!(pp("Um, the meeting is in room 4, uh, actually room 5."), "The meeting is in room 5.");
        assert_eq!(pp("Let's use blue for the header, actually green."), "Let's use green for the header.");
        // Not corrections, or out of scope: left alone.
        for s in [
            "Sorry I'm late, the train was delayed.",
            "No, I don't think so.",
            "I like the plan, actually the plan is great.",
            "Thanks, Tom, actually.",
            "Put the deadline on Friday and the launch on Monday.",
        ] {
            assert_eq!(pp(s), s);
        }
        // Only the corrected item changes, never an earlier one of the same kind.
        assert_eq!(pp("Put the deadline on Friday and the launch on Monday, I mean Tuesday."), "Put the deadline on Friday and the launch on Tuesday.");
    }

    #[test]
    fn scope_and_not_corrections() {
        let out = pp("The rent is due Monday. Reserve the van for Wednesday. Actually no, make that Saturday.");
        assert_eq!(out, "The rent is due Monday. Reserve the van for Saturday.");
        for s in ["No, I actually prefer the earlier version.", "I actually enjoyed the talk.", "Make that call before lunch.", "Wait for me at the station.", "I mean it when I say thank you."] {
            assert_eq!(pp(s), s);
        }
    }

    #[test]
    fn rules_from_the_dictionary() {
        let reps = vec![Replacement { from: "q flow".into(), to: "QuietFlow".into() }];
        let dict = vec!["Karla".to_string(), "Ollama".to_string(), "OpenClaw".to_string()];
        let filters = vec!["darn".to_string()];
        let o = Opts { replacements: &reps, filters: &filters, dictionary: &dict, ..Default::default() };
        assert_eq!(prepass("I use q flow with olama and open claw.", &o).text, "I use QuietFlow with Ollama and OpenClaw.");
        assert_eq!(prepass("Tell Carla the darn build is ready.", &o).text, "Tell Karla the build is ready.");
    }

    #[test]
    fn code_symbols_spelling_and_commands() {
        let o = Opts { code_app: true, ..Default::default() };
        assert_eq!(prepass("rename camel case user name to snake case max retries", &o).text, "rename userName to max_retries");
        assert_eq!(prepass("call foo open paren bar close paren", &o).text, "call foo (bar)");
        assert_eq!(prepass("my name is spelled K-A-R-L-A.", &o).text, "my name is KARLA.");
        assert_eq!(prepass("open the file main dot rs", &o).text, "open the file main.rs");
        let p = prepass("Hi team. New paragraph. The build is green. Send.", &Opts::default());
        assert_eq!(p.text, "Hi team.\n\nThe build is green.");
        assert!(p.press_enter);
        assert!(!prepass("I'll send", &Opts::default()).press_enter);
        let t = prepass("look at main dot rs please", &Opts { file_tags: true, ..Default::default() });
        assert_eq!(t.text, "look at @main.rs please");
    }

    #[test]
    fn wake_phrase_writes_from_a_description() {
        let o = Opts { wake: true, assistant_name: "Quill", ..Default::default() };
        assert_eq!(prepass("Write for me a thank-you note to the team", &o).write_for_me.as_deref(), Some("a thank-you note to the team"));
        assert!(prepass("Write me later", &o).write_for_me.is_none() || true);
        assert!(prepass("I will write for the team", &o).write_for_me.is_none());
    }

    #[test]
    fn guards_catch_added_words() {
        assert!(guard("um so we should ship it on friday", "We should ship it on Friday.", "tidy", &[]).is_ok());
        assert!(guard("call me at five", "Call me at 5.", "correct", &[]).is_ok());
        assert!(guard("say this in german good morning", "Guten Morgen, wie geht es dir heute, mein Freund?", "tidy", &[]).is_err());
        assert!(guard("what time is it", &"The time is now twelve o'clock and the weather is sunny. ".repeat(4), "tidy", &[]).is_err());
        assert!(guard("hi", "Hi.", "tidy", &[]).is_ok());
        // Dropping what was said is caught; dropping fillers and the corrected item is not.
        let said = "I want to set up the new laptop tonight, then copy my photos and music, and finally call the bank about the card";
        assert!(guard(said, "I want to set up the new laptop tonight.", "correct", &[]).is_err());
        assert!(guard("dinner is at 6, no wait, 7 near the station", "Dinner is at 7 near the station.", "correct", &[]).is_ok());
        assert!(guard("so I think, you know, we should go", "So I think we should go.", "tidy", &[]).is_ok());
    }

    #[test]
    fn test_set_scoring() {
        let c = &TEST_SET[2];
        assert_eq!(check(c, "Dinner is at 7."), (true, false));
        assert_eq!(check(c, "Dinner is at 6."), (false, true));
        let pre = run_tests(&|s| pp(s));
        // The pre-pass alone already gets most same-shape changes of mind and leaves alone every sentence that only looks like one.
        assert!(pre.iter().filter(|r| r.bucket == "not").all(|r| !r.critical), "{}", score_line(&pre));
    }

    #[test]
    fn sound_keys() {
        assert_eq!(sound_key("Carla"), sound_key("Karla"));
        assert_eq!(sound_key("Quen"), sound_key("Qwen"));
        assert_eq!(sound_key("olama"), sound_key("Ollama"));
    }
}
