//! The pages beside Home, Tone, Vocabulary and Saved phrases: Meetings (meeting notes and file
//! transcription), Stats, Rewrites, Notepad (notes, reminders and agenda), Help, and the
//! first-start guide.

use crate::controller::ToastKind;
use crate::hotkey;
use crate::meetings::{self, Meeting};
use crate::store::{self, Note, Reminder, Transform};
use crate::theme::{accent, bad, good, info_bg, ink, soft};
use crate::ui::*;
use chrono::{Datelike, Local, TimeZone};
use eframe::egui::{self, Color32, Frame, Margin, RichText, Rounding, Vec2};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The file-transcription worker is running.
static FILE_WORKER: AtomicBool = AtomicBool::new(false);

fn when(ts: i64) -> String {
    Local.timestamp_opt(ts, 0).single().map(|d| d.format("%-d %b %Y, %H:%M").to_string()).unwrap_or_default()
}

fn desktop() -> std::path::PathBuf {
    dirs::desktop_dir().or_else(dirs::home_dir).unwrap_or_default()
}

/// A file name made from a title (letters, digits, spaces and dashes only).
fn safe_name(t: &str) -> String {
    let s: String = t.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { ' ' }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() {
        "meeting".into()
    } else {
        s.chars().take(60).collect()
    }
}

/// A small level meter.
fn meter(ui: &mut egui::Ui, label: &str, level: f32, color: Color32) {
    ui.horizontal(|ui| {
        ui.add_sized([60.0, 18.0], egui::Label::new(muted(label).size(12.5)));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(180.0, 8.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, Rounding::same(4.0), soft());
        let f = (level.max(0.0).sqrt() * 3.0).clamp(0.0, 1.0);
        let mut r = rect;
        r.set_width(rect.width() * f);
        ui.painter().rect_filled(r, Rounding::same(4.0), color);
    });
}

impl QuietApp {
    // ================================================================ Meetings

    pub(crate) fn meetings_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        title(ui, "Meetings", "Meeting notes without a bot joining the call. Your microphone and the computer's sound are kept as two tracks, “You” and “Others”.");
        if crate::system::policy().meetings_off {
            card(ui, |ui| {
                ui.label(RichText::new("Your organisation has turned meeting recording off on this computer.").color(bad()));
            });
            return;
        }
        self.consent_dialog(ctx);
        match meetings::live_view() {
            Some(v) => self.meeting_live(ui, ctx, v),
            None => self.meeting_start_card(ui),
        }
        ui.add_space(12.0);
        match self.meeting_open {
            Some(id) => self.meeting_detail(ui, ctx, id),
            None => self.meeting_list(ui, ctx),
        }
        ui.add_space(12.0);
        self.files_card(ui, ctx);
    }

    fn start_meeting_now(&mut self) {
        let st = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
        match meetings::start(&st, self.meeting_brief.trim()) {
            Ok(()) => {
                self.meeting_live_notes.clear();
                self.meeting_brief.clear();
                *self.meeting_aux.lock().unwrap() = None;
            }
            Err(e) => self.toast(ToastKind::Bad, e),
        }
    }

    fn consent_dialog(&mut self, ctx: &egui::Context) {
        if !self.meeting_consent_open {
            return;
        }
        let each_time = crate::system::policy().consent_each_time;
        let id = egui::Id::new("consent_dont_ask");
        let mut dont_ask = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
        let (mut go, mut cancel) = (false, false);
        egui::Window::new(RichText::new("Before you record").strong())
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([440.0, 0.0])
            .show(ctx, |ui| {
                ui.label(RichText::new("Tell everyone in the meeting that you are recording it.").color(ink()));
                ui.add(egui::Label::new(muted("In many places it's the law that everyone agrees to being recorded. QuietFlow records your microphone and this computer's sound; nothing joins the call and nothing leaves this computer unless your speech or AI service is online.").size(13.0)).wrap());
                if !each_time {
                    ui.checkbox(&mut dont_ask, "Don't ask me again");
                }
                ui.horizontal(|ui| {
                    go = dark_button(ui, "Everyone knows, start").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        ctx.data_mut(|d| d.insert_temp(id, dont_ask));
        if go {
            self.meeting_consent_open = false;
            if dont_ask && !each_time {
                self.store.lock().unwrap().settings.meeting_consent_ack = true;
                self.mark();
            }
            self.start_meeting_now();
        } else if cancel {
            self.meeting_consent_open = false;
        }
    }

    fn meeting_start_card(&mut self, ui: &mut egui::Ui) {
        let mut start = false;
        let mut changed = false;
        let (template, sys_audio) = {
            let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            (s.settings.meeting_template.clone(), s.settings.meeting_system_audio)
        };
        let mut pick = None;
        card(ui, |ui| {
            heading(ui, "Take notes on a meeting");
            ui.label(muted(if sys_audio {
                "Works with Zoom, Teams, Google Meet, Webex, Slack, or a phone call on speaker. The live transcript grows every 30 seconds; the notes are written when you stop."
            } else {
                "Only your microphone is recorded (turn on the computer's sound in Settings → Integrations → Meetings to hear the others too)."
            }));
            ui.add(egui::TextEdit::multiline(&mut self.meeting_brief).hint_text("What do you want from this meeting? (optional: it guides the notes)").desired_rows(2).desired_width(f32::INFINITY));
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("Notes as"));
                for (id, label, what) in store::MEETING_TEMPLATES {
                    if ui.selectable_label(template == *id, *label).on_hover_text(*what).clicked() {
                        pick = Some(id.to_string());
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                start = dark_button(ui, "⏺  Start recording").clicked();
                let n = meetings::finishing();
                if n > 0 {
                    ui.spinner();
                    ui.label(muted(format!("Writing the notes for {n} meeting{}…", if n == 1 { "" } else { "s" })).size(12.5));
                }
            });
        });
        if let Some(t) = pick {
            self.store.lock().unwrap().settings.meeting_template = t;
            changed = true;
        }
        if changed {
            self.mark();
        }
        if start {
            let ack = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.meeting_consent_ack;
            if ack && !crate::system::policy().consent_each_time {
                self.start_meeting_now();
            } else {
                self.meeting_consent_open = true;
            }
        }
    }

    fn meeting_live(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, v: meetings::LiveView) {
        let mut stop = false;
        let mut mark = false;
        let st = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
        let combo = hotkey::chord_name(&st.bookmark_keys);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                dot(ui, bad());
                ui.label(RichText::new(format!("Recording  {}", meetings::stamp(v.secs))).size(18.0).strong().color(ink()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    stop = dark_button(ui, "Stop and write the notes").clicked();
                    mark = ui.button("Bookmark").on_hover_text(if st.bookmark_keys.is_empty() { "Or say “bookmark that”".to_string() } else { format!("Or press {combo}") }).clicked();
                });
            });
            meter(ui, "You", v.you_level, accent());
            meter(ui, "Others", v.others_level, good());
            if let Some(n) = &v.others_note {
                ui.label(muted(n).size(12.5));
            }
            if !v.brief.is_empty() {
                ui.label(muted(format!("Goal: {}", v.brief)).size(13.0));
            }
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                cols[0].label(RichText::new("Live transcript").strong().color(ink()));
                egui::ScrollArea::vertical().id_salt("live_transcript").max_height(260.0).stick_to_bottom(true).show(&mut cols[0], |ui| {
                    if v.segments.is_empty() {
                        ui.label(muted("The first words appear about 30 seconds in."));
                    }
                    for s in &v.segments {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(muted(meetings::stamp(s.t)).size(12.0).monospace());
                            ui.label(RichText::new(format!("{}:", s.who)).strong().color(if s.who == "You" { accent() } else { good() }));
                            ui.label(RichText::new(&s.text).color(ink()));
                        });
                    }
                });
                cols[1].label(RichText::new("My notes").strong().color(ink()));
                let r = cols[1].add(egui::TextEdit::multiline(&mut self.meeting_live_notes).hint_text("Type your own notes; they're kept with the meeting and used for the summary.").desired_rows(11).desired_width(f32::INFINITY));
                if r.changed() {
                    meetings::set_live_notes(&self.meeting_live_notes);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("What did I miss?").on_hover_text("A recap of the last five minutes").clicked() {
                    let st2 = st.clone();
                    run_test(&self.meeting_aux, ctx, move || meetings::what_did_i_miss(&st2));
                }
                if ui.button("Suggest questions").clicked() {
                    let st2 = st.clone();
                    run_test(&self.meeting_aux, ctx, move || meetings::suggest_questions(&st2));
                }
            });
            status_line(ui, &self.meeting_aux);
            if !v.bookmarks.is_empty() {
                ui.label(muted(v.bookmarks.iter().map(|b| format!("Bookmark {} {}", meetings::stamp(b.t), b.label).trim().to_string()).collect::<Vec<_>>().join("  ·  ")).size(12.5));
            }
        });
        if mark {
            let m = meetings::bookmark_now("");
            self.toast(ToastKind::Info, m);
        }
        if stop {
            let c2 = ctx.clone();
            let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c2.request_repaint());
            if let Some(id) = meetings::stop(self.store.clone(), self.live.clone(), wake) {
                self.meeting_open = Some(id);
            }
            self.meetings_cache = None;
        }
    }

    /// The saved meetings, read again every few seconds (the notes are written in the background).
    fn meeting_list_cached(&mut self) -> Vec<Meeting> {
        let stale = self.meetings_cache.as_ref().map(|(t, _)| t.elapsed() > Duration::from_secs(3)).unwrap_or(true);
        if stale {
            self.meetings_cache = Some((Instant::now(), meetings::list()));
        }
        self.meetings_cache.as_ref().map(|c| c.1.clone()).unwrap_or_default()
    }

    fn meeting_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let list = self.meeting_list_cached();
        let st = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
        let mut open = None;
        let mut import: Option<String> = None;
        let path_id = egui::Id::new("meeting_import_path");
        let mut import_path: String = ctx.data(|d| d.get_temp::<String>(path_id)).unwrap_or_default();
        card(ui, |ui| {
            heading(ui, "Earlier recordings");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.meeting_search).hint_text("🔍 Search what was said").desired_width(260.0));
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.meeting_question).hint_text("Ask anything across your meetings…").desired_width(360.0));
                if ui.button("Ask").clicked() && !self.meeting_question.trim().is_empty() {
                    let (q, st2) = (self.meeting_question.trim().to_string(), st.clone());
                    run_test(&self.meeting_answer, ctx, move || meetings::ask_all(&q, &st2).map(|(a, _)| a));
                }
            });
            status_line(ui, &self.meeting_answer);
            ui.add_space(4.0);
            let q = self.meeting_search.trim().to_lowercase();
            let shown: Vec<&Meeting> = list
                .iter()
                .filter(|m| {
                    q.is_empty()
                        || format!("{} {} {}", m.title, m.summary, m.notes).to_lowercase().contains(&q)
                        || m.segments.iter().any(|s| s.text.to_lowercase().contains(&q))
                })
                .collect();
            if list.is_empty() {
                ui.label(muted("Nothing recorded yet. Start above, or add a transcript from another tool below."));
            } else if shown.is_empty() {
                ui.label(muted("No meeting mentions that."));
            }
            for m in shown.iter().take(50) {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let title = if m.title.is_empty() { "Meeting" } else { &m.title };
                    if ui.add(egui::Label::new(RichText::new(title).strong().color(ink())).sense(egui::Sense::click())).clicked() {
                        open = Some(m.id);
                    }
                    ui.label(muted(format!("{} · {}", when(m.started), meetings::stamp(m.secs))).size(12.5));
                    match m.status.as_str() {
                        "finishing" => {
                            ui.spinner();
                            ui.label(muted("writing the notes…").size(12.5));
                        }
                        "failed" => {
                            ui.label(RichText::new("notes failed").color(bad()).size(12.5));
                        }
                        _ => {}
                    }
                    if m.imported {
                        ui.label(muted("from a file").size(12.5));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Open").clicked() {
                            open = Some(m.id);
                        }
                    });
                });
                if !q.is_empty() {
                    for s in m.segments.iter().filter(|s| s.text.to_lowercase().contains(&q)).take(3) {
                        ui.label(muted(format!("[{}] {}: {}", meetings::stamp(s.t), s.who, s.text)).size(12.5));
                    }
                } else if let Some(first) = m.summary.lines().find(|l| !l.trim().is_empty()) {
                    ui.label(muted(first.trim_start_matches(['#', '-', ' '])).size(12.5));
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut import_path).hint_text("A transcript's path (.vtt, .srt, .txt, .md)").desired_width(340.0));
                if ui.button("Add from a file").clicked() && !import_path.trim().is_empty() {
                    import = Some(import_path.trim().trim_matches('"').to_string());
                }
            });
        });
        ctx.data_mut(|d| d.insert_temp(path_id, import_path.clone()));
        if let Some(p) = import {
            match meetings::import(std::path::Path::new(&p)) {
                Ok(m) => {
                    meetings::save(&m);
                    self.toast(ToastKind::Good, format!("Added “{}”", m.title));
                    ctx.data_mut(|d| d.insert_temp(path_id, String::new()));
                    self.meetings_cache = None;
                    self.meeting_open = Some(m.id);
                    // Notes for the added transcript, in the background.
                    let (st2, c2) = (st.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        if let Some(mut m) = meetings::load(m.id) {
                            if m.summary.is_empty() {
                                if let Ok(s) = meetings::summarize(&m, &st2) {
                                    m.summary = s;
                                    m.status = "done".into();
                                    meetings::save(&m);
                                }
                            }
                        }
                        c2.request_repaint();
                    });
                }
                Err(e) => self.toast(ToastKind::Bad, e),
            }
        }
        if open.is_some() {
            self.meeting_open = open;
            *self.meeting_answer.lock().unwrap() = None;
            self.meeting_question.clear();
        }
    }

    fn meeting_detail(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, id: i64) {
        let list = self.meeting_list_cached();
        let Some(m) = list.iter().find(|m| m.id == id).cloned().or_else(|| meetings::load(id)) else {
            self.meeting_open = None;
            return;
        };
        let st = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
        let mut back = false;
        let mut delete = false;
        let mut retry = false;
        let confirm_id = egui::Id::new(("delete_meeting", id));
        let confirming = ctx.data(|d| d.get_temp::<bool>(confirm_id)).unwrap_or(false);
        if ui.button("← Earlier recordings").clicked() {
            back = true;
        }
        ui.add_space(4.0);
        ui.label(RichText::new(if m.title.is_empty() { "Meeting" } else { &m.title }).size(22.0).strong().color(ink()));
        let template = store::MEETING_TEMPLATES.iter().find(|t| t.0 == m.template).map(|t| t.1).unwrap_or("General");
        ui.label(muted(format!("{} · {} · {}", when(m.started), meetings::stamp(m.secs), template)).size(13.0));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if !m.you_audio.is_empty() {
                if ui.button("Play").clicked() {
                    meetings::play(&m);
                }
                if ui.button("Stop playing").clicked() {
                    crate::audio::stop_playing();
                }
            }
            ui.label(muted("Export:"));
            for (f, label) in [("md", "Markdown"), ("txt", "Text"), ("json", "JSON"), ("srt", "SRT captions"), ("vtt", "VTT captions")] {
                if ui.small_button(label).clicked() {
                    let p = desktop().join(format!("{} {}.{f}", safe_name(&m.title), Local.timestamp_opt(m.started, 0).single().map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()));
                    match std::fs::write(&p, meetings::export(&m, f)) {
                        Ok(()) => self.toast(ToastKind::Good, format!("Saved {}", short_path(&p))),
                        Err(e) => self.toast(ToastKind::Bad, e.to_string()),
                    }
                }
            }
            if ui.small_button("Copy notes").clicked() {
                ctx.copy_text(meetings::export(&m, "md"));
                self.toast(ToastKind::Good, "Copied the notes");
            }
            if confirming {
                if ui.add(egui::Button::new(RichText::new("Delete for good").color(bad()))).clicked() {
                    delete = true;
                }
                if ui.small_button("Keep it").clicked() {
                    ctx.data_mut(|d| d.insert_temp(confirm_id, false));
                }
            } else if ui.small_button("Delete").clicked() {
                ctx.data_mut(|d| d.insert_temp(confirm_id, true));
            }
        });
        ui.add_space(8.0);
        match m.status.as_str() {
            "finishing" => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(muted("Transcribing carefully and writing the notes. You can start another meeting meanwhile."));
                });
            }
            "failed" => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("The notes couldn't be written: {}", m.error)).color(bad()));
                    retry = ui.button("Try again").clicked();
                });
            }
            _ => {}
        }
        card(ui, |ui| {
            heading(ui, "Notes");
            if m.summary.trim().is_empty() {
                ui.label(muted("No notes yet."));
            } else {
                ui.add(egui::Label::new(RichText::new(&m.summary).color(ink())).wrap().selectable(true));
            }
            if !m.notes.trim().is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("My notes").strong().color(ink()));
                ui.add(egui::Label::new(RichText::new(m.notes.trim()).color(ink())).wrap().selectable(true));
            }
            if !m.bookmarks.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("Bookmarks").strong().color(ink()));
                for b in &m.bookmarks {
                    ui.label(muted(format!("{}  {}", meetings::stamp(b.t), b.label)));
                }
            }
        });
        ui.add_space(10.0);
        card(ui, |ui| {
            heading(ui, "Ask about this meeting");
            for (q, a) in &m.chat {
                ui.label(RichText::new(format!("You: {q}")).strong().color(ink()));
                ui.add(egui::Label::new(RichText::new(a).color(ink())).wrap().selectable(true));
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.meeting_question).hint_text("e.g. What did we decide about the launch date?").desired_width(380.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Ask").clicked() || enter) && !self.meeting_question.trim().is_empty() {
                    let (q, st2) = (self.meeting_question.trim().to_string(), st.clone());
                    self.meeting_question.clear();
                    run_test(&self.meeting_answer, ctx, move || {
                        let mut m = meetings::load(id).ok_or("That meeting is gone.")?;
                        meetings::ask_meeting(&mut m, &q, &st2)
                    });
                    self.meetings_cache = None;
                }
            });
            status_line(ui, &self.meeting_answer);
        });
        ui.add_space(10.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                heading(ui, "Transcript");
                if ui.small_button("Copy").clicked() {
                    ctx.copy_text(meetings::transcript_text(&m.segments));
                }
            });
            egui::ScrollArea::vertical().id_salt("meeting_transcript").max_height(420.0).show(ui, |ui| {
                if m.segments.is_empty() {
                    ui.label(muted("Nothing was heard."));
                }
                for s in &m.segments {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(muted(meetings::stamp(s.t)).size(12.0).monospace());
                        ui.label(RichText::new(format!("{}:", s.who)).strong().color(if s.who == "You" { accent() } else { good() }));
                        ui.add(egui::Label::new(RichText::new(&s.text).color(ink())).wrap().selectable(true));
                    });
                }
            });
        });
        if retry {
            let (c2, mut mm) = (ctx.clone(), m.clone());
            mm.status = "finishing".into();
            meetings::save(&mm);
            self.meetings_cache = None;
            std::thread::spawn(move || {
                if let Err(e) = meetings::finalize(&mut mm, &st) {
                    mm.status = "failed".into();
                    mm.error = e;
                    meetings::save(&mm);
                }
                c2.request_repaint();
            });
        }
        if delete {
            meetings::delete(id);
            self.meetings_cache = None;
            self.meeting_open = None;
            self.toast(ToastKind::Info, "Deleted the meeting and its recordings");
        } else if back {
            self.meeting_open = None;
        }
    }

    fn files_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Files dropped on the window while this page is open.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        let mut add: Vec<std::path::PathBuf> = dropped;
        card(ui, |ui| {
            heading(ui, "Transcribe recordings and videos");
            ui.label(muted("Audio or video files (wav, mp3, m4a, flac, ogg, mp4, mov, mkv…). Drop them on this window or type a path. The text is saved next to each file. Captions need Whisper on this PC; other files than WAV need ffmpeg."));
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("Save as"));
                for (id, label) in [("text", "text"), ("srt", "SRT captions"), ("vtt", "VTT captions")] {
                    if ui.selectable_label(self.files_format == id, label).clicked() {
                        self.files_format = id.into();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.files_path).hint_text("A file's path").desired_width(380.0));
                if ui.button("Transcribe").clicked() && !self.files_path.trim().is_empty() {
                    add.push(std::path::PathBuf::from(self.files_path.trim().trim_matches('"')));
                    self.files_path.clear();
                }
            });
            let jobs = self.files.lock().unwrap().clone();
            let mut clear = false;
            for j in jobs.iter().rev().take(12) {
                ui.horizontal_wrapped(|ui| {
                    if !j.done {
                        ui.spinner();
                    } else {
                        dot(ui, if j.failed { bad() } else { good() });
                    }
                    ui.label(RichText::new(j.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).color(ink()));
                    ui.label(RichText::new(&j.status).color(if j.failed { bad() } else { muted_c() }).size(12.5));
                    if j.done && !j.failed && ui.small_button("Show").clicked() {
                        crate::system::reveal(std::path::Path::new(&j.result));
                    }
                });
            }
            if jobs.iter().any(|j| j.done) && ui.small_button("Clear finished").clicked() {
                clear = true;
            }
            if clear {
                self.files.lock().unwrap().retain(|j| !j.done);
            }
        });
        if !add.is_empty() {
            let fmt = self.files_format.clone();
            {
                let mut f = self.files.lock().unwrap();
                for p in add {
                    f.push(FileJob { path: p, status: format!("waiting ({fmt})"), result: fmt.clone(), done: false, failed: false });
                }
            }
            self.start_file_worker(ctx);
        }
    }

    /// One file at a time, in the background.
    fn start_file_worker(&self, ctx: &egui::Context) {
        if FILE_WORKER.swap(true, Ordering::SeqCst) {
            return;
        }
        let (files, store, c2) = (self.files.clone(), self.store.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                let next = {
                    let mut f = files.lock().unwrap();
                    f.iter_mut().position(|j| !j.done && !j.status.starts_with("transcribing")).map(|i| {
                        f[i].status = "transcribing…".into();
                        (i, f[i].path.clone(), f[i].result.clone())
                    })
                };
                let Some((i, path, fmt)) = next else { break };
                c2.request_repaint();
                let (st, dict) = {
                    let s = store.lock().unwrap();
                    (s.settings.clone(), s.dictionary.clone())
                };
                let r = transcribe_one(&st, &dict, &path, &fmt);
                {
                    let mut f = files.lock().unwrap();
                    if let Some(j) = f.get_mut(i) {
                        j.done = true;
                        match r {
                            Ok(out) => {
                                j.status = format!("✔ saved {}", out.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
                                j.result = out.display().to_string();
                            }
                            Err(e) => {
                                j.failed = true;
                                j.status = e;
                            }
                        }
                    }
                }
                c2.request_repaint();
            }
            FILE_WORKER.store(false, Ordering::SeqCst);
        });
    }

    // ================================================================ Stats

    pub(crate) fn stats_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let items: Vec<&store::Entry> = s.history.iter().filter(|e| !e.dismissed && !e.failed).collect();
        let words: usize = items.iter().map(|e| e.words).sum();
        let secs: f32 = items.iter().map(|e| e.secs).sum();
        let week = week_words(&s);
        let wpm = if secs > 5.0 { (items.iter().filter(|e| e.secs > 0.0).map(|e| e.words).sum::<usize>() as f32 / (secs / 60.0)).round() as usize } else { 0 };
        // Typing at about 40 words a minute, minus the time spent talking.
        let saved_min = ((words as f32 / 40.0) - secs / 60.0).max(0.0);
        let mut by_day: HashMap<chrono::NaiveDate, usize> = HashMap::new();
        for e in &items {
            if let Some(d) = Local.timestamp_opt(e.ts, 0).single() {
                *by_day.entry(d.date_naive()).or_default() += e.words.max(1);
            }
        }
        let today = Local::now().date_naive();
        let mut streak = 0;
        let mut d = if by_day.contains_key(&today) { today } else { today.pred_opt().unwrap_or(today) };
        while by_day.contains_key(&d) {
            streak += 1;
            d = match d.pred_opt() {
                Some(p) => p,
                None => break,
            };
        }
        let mut apps: HashMap<String, usize> = HashMap::new();
        for e in &items {
            let a = if e.app.is_empty() { "Other".to_string() } else { e.app.trim_end_matches(".exe").to_string() };
            *apps.entry(a).or_default() += e.words;
        }
        let mut apps: Vec<(String, usize)> = apps.into_iter().collect();
        apps.sort_by(|a, b| b.1.cmp(&a.1));
        let mut modes: HashMap<String, usize> = HashMap::new();
        for e in &items {
            *modes.entry(if e.mode.is_empty() { "dictate".to_string() } else { e.mode.clone() }).or_default() += 1;
        }
        let count = items.len();
        // The wait, over the last 30 timed dictations.
        let recent: Vec<&store::Entry> = items.iter().filter(|e| e.ms > 0).take(30).copied().collect();
        let mean = |v: &[u64]| if v.is_empty() { 0.0 } else { v.iter().sum::<u64>() as f32 / v.len() as f32 / 1000.0 };
        let avg_total = mean(&recent.iter().map(|e| e.ms).collect::<Vec<_>>());
        let timed: Vec<&store::Entry> = recent.iter().filter(|e| e.speech_ms > 0).copied().collect();
        let avg_speech = mean(&timed.iter().map(|e| e.speech_ms).collect::<Vec<_>>());
        let cleaned: Vec<u64> = timed.iter().filter(|e| e.polish_ms > 0).map(|e| e.polish_ms).collect();
        let avg_cleanup = mean(&cleaned);
        let (timed_n, no_wait, recent_n) = (timed.len(), timed.len() - cleaned.len(), recent.len());
        drop(s);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Stats").size(28.0).strong().color(ink()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Save as a picture").on_hover_text("Saves your stats card to your Pictures folder").clicked() {
                    let r = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("stats_card_rect")));
                    if let Some(r) = r {
                        self.card_shot = Some(r);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                    }
                }
            });
        });
        ui.label(muted("Only counted on this computer, from your history."));
        ui.add_space(12.0);

        let resp = ui.scope(|ui| {
            card(ui, |ui| {
                let tiles = [
                    (fmt_num(words), "words dictated"),
                    (fmt_num(week), "this week"),
                    (format!("{wpm}"), "words a minute"),
                    (fmt_minutes(saved_min), "saved vs typing"),
                    (format!("{streak}"), if streak == 1 { "day in a row" } else { "days in a row" }),
                ];
                ui.columns(tiles.len(), |cols| {
                    for (col, (big, small)) in cols.iter_mut().zip(tiles.iter()) {
                        Frame::none().fill(soft()).rounding(Rounding::same(12.0)).inner_margin(Margin::symmetric(14.0, 12.0)).show(col, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(big).size(24.0).strong().color(ink()));
                            ui.label(muted(*small).size(12.5));
                        });
                    }
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Activity").strong().color(ink()));
                activity_map(ui, &by_day, today);
                ui.label(muted(format!("{count} dictations · QuietFlow")).size(11.5));
            })
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("stats_card_rect"), resp.response.rect));
        ui.add_space(12.0);
        card(ui, |ui| {
            heading(ui, "Speed");
            if recent_n == 0 {
                ui.label(muted("Dictate a few times and the wait shows here."));
                return;
            }
            ui.label(RichText::new(format!("{avg_total:.1} s from letting go to typed text")).size(20.0).strong().color(ink()));
            if timed_n > 0 {
                let ai_part = if cleaned.is_empty() { "no AI wait".to_string() } else { format!("AI cleanup {avg_cleanup:.1} s") };
                ui.label(muted(format!(
                    "Speech to words {avg_speech:.1} s · {ai_part} · {no_wait} of the last {timed_n} were typed without waiting for the AI"
                )));
            }
            ui.label(muted("Quicker: Settings → AI cleanup → Speed (and Speed check), and Settings → Speech → Keep the speech model ready.").size(12.5));
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            heading(ui, "Where you dictate");
            if apps.is_empty() {
                ui.label(muted("Dictate somewhere and it shows here."));
            }
            let top = apps.first().map(|a| a.1).unwrap_or(1).max(1);
            for (app, w) in apps.iter().take(8) {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(170.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_width(170.0);
                        ui.add(egui::Label::new(RichText::new(app).color(ink())).truncate());
                    });
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(260.0, 10.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, Rounding::same(5.0), soft());
                    let mut r = rect;
                    r.set_width(rect.width() * (*w as f32 / top as f32));
                    ui.painter().rect_filled(r, Rounding::same(5.0), accent());
                    ui.label(muted(format!("{} words", fmt_num(*w))).size(12.5));
                });
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            heading(ui, "How you use it");
            ui.horizontal_wrapped(|ui| {
                for (id, label) in [("dictate", "dictations"), ("command", "voice edits"), ("ask", "questions"), ("transform", "rewrites"), ("scratch", "notes")] {
                    let n = modes.get(id).copied().unwrap_or(0);
                    ui.label(RichText::new(format!("{n} {label}")).color(if n > 0 { ink() } else { muted_c() }));
                    ui.add_space(10.0);
                }
            });
        });
    }

    // ================================================================ Rewrites

    pub(crate) fn rewrites_page(&mut self, ui: &mut egui::Ui) {
        title(ui, "Rewrites", "Select text in any app, press a rewrite's keys, and the text is rewritten in place. A rewrite has no keys until you record them below. “Before and after” then shows what changed.");
        let mut changed = false;
        {
            let mut s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let names: Vec<String> = s.transforms.iter().map(|t| t.name.clone()).collect();
            let st = &mut s.settings;
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Finish each dictation with:").color(ink()));
                    egui::ComboBox::from_id_salt("auto_transform").selected_text(if st.auto_transform.is_empty() { "nothing".to_string() } else { st.auto_transform.clone() }).show_ui(ui, |ui| {
                        if ui.selectable_label(st.auto_transform.is_empty(), "nothing").clicked() {
                            st.auto_transform.clear();
                            changed = true;
                        }
                        for n in &names {
                            if ui.selectable_label(&st.auto_transform == n, n).clicked() {
                                st.auto_transform = n.clone();
                                changed = true;
                            }
                        }
                    });
                });
                ui.label(muted("The rewrite you pick runs after the cleanup, for example “Friendly email” while you answer mail. Rewrites use your AI cleanup service.").size(12.5));
            });
        }
        ui.add_space(12.0);
        let count = self.store.lock().unwrap_or_else(|e| e.into_inner()).transforms.len();
        let mut delete = None;
        for i in 0..count {
            let Some(t) = self.store.lock().unwrap_or_else(|e| e.into_inner()).transforms.get(i).cloned() else { break };
            let mut t2 = t.clone();
            let open = self.transform_open == Some(i);
            let mut toggle_open = false;
            let mut keys = t.keys.clone();
            let mut keys_changed = false;
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("✨").size(18.0));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&t.name).strong().size(16.0).color(ink()));
                        if !t.description.is_empty() {
                            ui.label(muted(&t.description).size(13.0));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !t.builtin && ui.small_button("Delete").clicked() {
                            delete = Some(i);
                        }
                        if ui.small_button(if open { "Done" } else { "Edit" }).clicked() {
                            toggle_open = true;
                        }
                    });
                });
                keys_changed = self.shortcut_row(ui, &format!("transform:{i}"), "Shortcut", &mut keys, true);
                if open {
                    ui.separator();
                    field_row(ui, "Name", &mut t2.name, false, "");
                    field_row(ui, "What it does", &mut t2.description, false, "one line");
                    ui.label(muted("Instructions for the AI"));
                    ui.add(egui::TextEdit::multiline(&mut t2.prompt).desired_rows(4).desired_width(f32::INFINITY));
                }
            });
            ui.add_space(8.0);
            if keys_changed {
                t2.keys = keys;
            }
            if t2 != t {
                if let Some(x) = self.store.lock().unwrap().transforms.get_mut(i) {
                    *x = t2;
                }
                changed = true;
            }
            if toggle_open {
                self.transform_open = if open { None } else { Some(i) };
            }
        }
        if let Some(i) = delete {
            self.store.lock().unwrap().transforms.remove(i);
            self.transform_open = None;
            changed = true;
        }
        ui.horizontal_wrapped(|ui| {
            if dark_button(ui, "+ Add a rewrite").clicked() {
                let mut s = self.store.lock().unwrap();
                s.transforms.push(Transform { name: "My rewrite".into(), description: String::new(), prompt: "Rewrite the text so that …".into(), keys: vec![], builtin: false });
                self.transform_open = Some(s.transforms.len() - 1);
                changed = true;
            }
            if ui.button("Put back the built-in ones").on_hover_text("Adds back any built-in rewrite you deleted and resets their wording").clicked() {
                let mut s = self.store.lock().unwrap();
                for b in store::builtin_transforms() {
                    match s.transforms.iter_mut().find(|t| t.builtin && t.name == b.name) {
                        Some(t) => {
                            let keys = t.keys.clone();
                            *t = b;
                            t.keys = keys;
                        }
                        None => s.transforms.push(b),
                    }
                }
                changed = true;
            }
        });
        if changed {
            self.mark();
        }
    }

    // ================================================================ Notepad

    pub(crate) fn notepad_page(&mut self, ui: &mut egui::Ui) {
        let scratch_keys = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.scratch_keys.clone();
        let sub = if scratch_keys.is_empty() {
            "Notes, lists, reminders and your agenda. Ask the assistant (“remind me to call Sam at 4”, “add milk to my shopping list”) or type here.".to_string()
        } else {
            format!("Notes, lists, reminders and your agenda. Hold {} to dictate a note, or ask the assistant.", hotkey::chord_name(&scratch_keys))
        };
        title(ui, "Notepad", &sub);
        let recording = matches!(self.live.lock().unwrap_or_else(|e| e.into_inner()).phase, crate::controller::Phase::Recording { .. });
        if dark_button(ui, if recording { "Stop and save the note" } else { "Dictate a note" }).clicked() {
            self.send(if recording { crate::controller::Cmd::UiStop } else { crate::controller::Cmd::UiStartMode(hotkey::Hold::Scratch) });
        }
        ui.add_space(10.0);
        self.reminders_card(ui);
        ui.add_space(12.0);
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.note_search).hint_text("🔍 Search notes").desired_width(240.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if dark_button(ui, "+ New note").clicked() {
                    let id = store::now() * 1000 + (Instant::now().elapsed().subsec_nanos() % 1000) as i64;
                    self.store.lock().unwrap().notes.insert(0, Note { id, title: String::new(), text: String::new(), ts: store::now(), pinned: false });
                    self.note_open = Some(id);
                    changed = true;
                }
            });
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.scratch).hint_text("Quick note… (Enter to add)").desired_width(ui.available_width() - 70.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Add").clicked() || enter) && !self.scratch.trim().is_empty() {
                    let text = std::mem::take(&mut self.scratch);
                    self.store.lock().unwrap().notes.insert(0, Note { id: store::now() * 1000, title: String::new(), text: text.trim().to_string(), ts: store::now(), pinned: false });
                    changed = true;
                }
            });
        });
        ui.add_space(8.0);
        let q = self.note_search.trim().to_lowercase();
        let mut notes = self.store.lock().unwrap_or_else(|e| e.into_inner()).notes.clone();
        notes.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.ts.cmp(&a.ts)));
        let shown: Vec<Note> = notes.into_iter().filter(|n| q.is_empty() || format!("{} {}", n.title, n.text).to_lowercase().contains(&q)).collect();
        if shown.is_empty() {
            ui.label(muted(if q.is_empty() { "No notes yet." } else { "No note matches." }));
        }
        let mut delete = None;
        for n in shown {
            let open = self.note_open == Some(n.id);
            let mut n2 = n.clone();
            let mut toggle = false;
            let mut copy = false;
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    if open {
                        ui.add(egui::TextEdit::singleline(&mut n2.title).hint_text("Title").desired_width(300.0).font(egui::TextStyle::Heading));
                    } else {
                        let t = if !n.title.is_empty() { n.title.clone() } else { n.text.lines().next().unwrap_or("").chars().take(60).collect() };
                        if ui.add(egui::Label::new(RichText::new(if t.is_empty() { "New note".to_string() } else { t }).strong().color(ink())).sense(egui::Sense::click())).clicked() {
                            toggle = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Delete").clicked() {
                            delete = Some(n.id);
                        }
                        copy = ui.small_button("Copy").clicked();
                        if ui.small_button(if n.pinned { "Unpin" } else { "📌 Pin" }).clicked() {
                            n2.pinned = !n2.pinned;
                        }
                        if ui.small_button(if open { "Done" } else { "Edit" }).clicked() {
                            toggle = true;
                        }
                        ui.label(muted(day_label(n.ts)).size(12.0));
                    });
                });
                if open {
                    ui.add(egui::TextEdit::multiline(&mut n2.text).desired_rows(6).desired_width(f32::INFINITY));
                } else if !n.text.is_empty() {
                    let preview: String = n.text.chars().take(400).collect();
                    ui.add(egui::Label::new(RichText::new(preview).color(ink())).wrap().selectable(true));
                }
            });
            ui.add_space(6.0);
            if copy {
                ui.ctx().copy_text(if n.title.is_empty() { n.text.clone() } else { format!("{}\n{}", n.title, n.text) });
                self.toast(ToastKind::Good, "Copied");
            }
            if n2 != n {
                n2.ts = if n2.pinned != n.pinned { n.ts } else { store::now() };
                if let Some(x) = self.store.lock().unwrap().notes.iter_mut().find(|x| x.id == n.id) {
                    *x = n2;
                }
                changed = true;
            }
            if toggle {
                self.note_open = if open { None } else { Some(n.id) };
            }
        }
        if let Some(id) = delete {
            self.store.lock().unwrap().notes.retain(|n| n.id != id);
            changed = true;
        }
        if changed {
            self.mark();
        }
    }

    fn reminders_card(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let id = egui::Id::new("reminder_input");
        let mut input: String = ui.ctx().data(|d| d.get_temp::<String>(id)).unwrap_or_default();
        let mut add: Option<&'static str> = None;
        let mut error = None;
        let reminders = self.store.lock().unwrap_or_else(|e| e.into_inner()).reminders.clone();
        let mut toggle_done = None;
        let mut delete = None;
        card(ui, |ui| {
            heading(ui, "Reminders and agenda");
            let mut open: Vec<&Reminder> = reminders.iter().filter(|r| !r.done).collect();
            open.sort_by_key(|r| r.due);
            if open.is_empty() {
                ui.label(muted("Nothing coming up."));
            }
            let mut last_day = String::new();
            for r in open {
                let day = day_label(r.due);
                if day != last_day {
                    ui.label(RichText::new(&day).size(12.5).strong().color(muted_c()));
                    last_day = day;
                }
                ui.horizontal_wrapped(|ui| {
                    let mut done = r.done;
                    if ui.checkbox(&mut done, "").changed() {
                        toggle_done = Some(r.id);
                    }
                    let time = Local.timestamp_opt(r.due, 0).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default();
                    let late = r.due < store::now();
                    ui.label(RichText::new(time).monospace().color(if late { bad() } else { accent() }));
                    ui.label(RichText::new(if r.kind == "appointment" { "📅" } else { "⏰" }));
                    ui.label(RichText::new(&r.text).color(ink()));
                    if x_button(ui).on_hover_text("Delete").clicked() {
                        delete = Some(r.id);
                    }
                });
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut input).hint_text("e.g. call Sam tomorrow at 4pm · dentist on Friday at 10").desired_width(340.0));
                if ui.button("Add reminder").clicked() {
                    add = Some("reminder");
                }
                if ui.button("Add appointment").clicked() {
                    add = Some("appointment");
                }
            });
            let done: Vec<&Reminder> = reminders.iter().filter(|r| r.done).collect();
            if !done.is_empty() {
                egui::CollapsingHeader::new(muted(format!("Done ({})", done.len()))).id_salt("done_reminders").show(ui, |ui| {
                    for r in done.iter().rev().take(30) {
                        ui.horizontal(|ui| {
                            let mut d = true;
                            if ui.checkbox(&mut d, "").changed() {
                                toggle_done = Some(r.id);
                            }
                            ui.label(muted(&r.text).strikethrough());
                            if x_button(ui).on_hover_text("Delete").clicked() {
                                delete = Some(r.id);
                            }
                        });
                    }
                });
            }
        });
        if let Some(kind) = add {
            match crate::assistant::parse_when(input.trim(), Local::now()) {
                Some((due, what)) if !what.trim().is_empty() => {
                    self.store.lock().unwrap().reminders.push(Reminder { id: store::now() * 1000 + self.store.lock().unwrap().reminders.len() as i64, text: what.trim().to_string(), due: due.timestamp(), kind: kind.into(), done: false, notified: false });
                    input.clear();
                    changed = true;
                }
                _ => error = Some("Say when, e.g. “tomorrow at 9”, “in 20 minutes” or “on Friday at 3pm”."),
            }
        }
        if let Some(e) = error {
            self.toast(ToastKind::Bad, e);
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, input));
        if let Some(rid) = toggle_done {
            if let Some(r) = self.store.lock().unwrap().reminders.iter_mut().find(|r| r.id == rid) {
                r.done = !r.done;
            }
            changed = true;
        }
        if let Some(rid) = delete {
            self.store.lock().unwrap().reminders.retain(|r| r.id != rid);
            changed = true;
        }
        if changed {
            self.mark();
        }
    }

    // ================================================================ Help

    pub(crate) fn help(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        title(ui, "Help", "Shortcuts, voice commands, and what to do when something doesn't work.");
        let shortcuts = self.all_shortcuts();
        card(ui, |ui| {
            heading(ui, "Your shortcuts");
            egui::Grid::new("help_shortcuts").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                for (name, keys) in shortcuts.iter().filter(|s| !s.1.is_empty()) {
                    ui.label(RichText::new(hotkey::chord_name(keys)).strong().color(ink()));
                    let mut n = name.clone();
                    if name == "hands-free" {
                        n.push_str(": press once to start listening, again to stop");
                    }
                    if let Some(c) = n.get_mut(0..1) {
                        c.make_ascii_uppercase();
                    }
                    ui.label(muted(n));
                    ui.end_row();
                }
                ui.label(RichText::new("Space").strong().color(ink()));
                ui.label(muted("In hands-free, hold to mute while you think"));
                ui.end_row();
                ui.label(RichText::new("Esc").strong().color(ink()));
                ui.label(muted("Cancel while recording (you can get the recording back from Home)"));
                ui.end_row();
            });
            ui.label(muted("Paste last, copy last, paste what you said, before and after, and the rewrites have no keys until you record them. Record or change keys in Settings → General → Keyboard shortcuts; each rewrite gets its keys on the Rewrites page.").size(12.5));
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            heading(ui, "Say it while dictating");
            for (say, does) in [
                ("“new line”, “new paragraph”", "a line break or a new paragraph"),
                ("“scratch that”", "removes the sentence before it"),
                ("“…at 6, actually 7”, “no wait”", "a correction: only the corrected part is kept"),
                ("“send” (at the end)", "presses Enter after typing"),
                ("“write for me …”", "describe what you want and it's written for you"),
                ("“camel case user name”, “open paren”", "code casing and symbols (Settings → Code)"),
                ("“bookmark that”", "a bookmark in the meeting being recorded"),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(say).strong().color(ink()));
                    ui.label(muted(does));
                });
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            heading(ui, "Something isn't working");
            for (q, a) in [
                ("Nothing is typed", "Make sure the cursor is in a text box. Some apps don't take pastes: try Settings → System → Typing the result → “type it key by key”. If there's no text box, the words go to the Notepad."),
                ("The shortcut does nothing", "Resume QuietFlow if paused. Use Settings → General → Keyboard shortcuts → Test shortcut. If a key is missing, try F9. On a Mac, allow Accessibility and Input Monitoring."),
                ("It starts and stops without typing", "On Home, click Start dictation, speak and click Finish. If the meter stays flat, check the selected microphone in Settings → General. If the transcript appears in History, check Settings → System → Typing the result."),
                ("It hears the wrong words", "Add names and terms to your Vocabulary, pick a bigger Whisper model (Settings → Speech), or set your language instead of “detect automatically”. A closer microphone helps most."),
                ("It's slow", "Use a smaller Whisper model, the NVIDIA version if you have one, or a faster AI (Speed: Fastest). Settings → AI cleanup → Speed check tells you how long the AI takes."),
                ("No microphone", "Plug it in and pick it in Settings → General → Microphone; it appears without restarting. On Windows, allow microphone access for desktop apps in Privacy settings."),
                ("The AI changed my meaning", "QuietFlow pastes your own words when the AI adds words you didn't say. Lower the cleanup level in Tone, or run the test set in Settings → AI cleanup."),
                ("Linux with Wayland", "Typing needs wtype or ydotool installed; shortcuts work in X11 apps and with the floating bar."),
            ] {
                egui::CollapsingHeader::new(RichText::new(q).color(ink())).id_salt(q).show(ui, |ui| {
                    ui.add(egui::Label::new(muted(a)).wrap());
                });
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            heading(ui, "Logs and your data");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Show the log").clicked() {
                    self.log_view = Some(crate::system::read_log(&crate::system::log_path(), 200));
                }
                if ui.button("Open the data folder").clicked() {
                    crate::system::reveal(&store::data_dir());
                }
                if dark_button(ui, "Report a problem").on_hover_text("Saves a zip on your Desktop with the logs and settings (no keys, no history)").clicked() {
                    *self.misc.lock().unwrap() = Some(match crate::system::report_problem() {
                        Ok(p) => (true, format!("✔ Saved {}. Send it to whoever helps you.", short_path(&p))),
                        Err(e) => (false, e),
                    });
                }
                if ui.button("Show the first-start guide again").clicked() {
                    self.store.lock().unwrap().settings.onboarded = false;
                    self.onboarding_step = 0;
                    self.mark();
                }
            });
            status_line(ui, &self.misc);
            if let Some(text) = &self.log_view {
                egui::ScrollArea::vertical().max_height(240.0).id_salt("help_log").show(ui, |ui| {
                    ui.label(RichText::new(if text.is_empty() { "(empty)" } else { text }).monospace().size(11.5).color(ink()));
                });
            }
            let data = store::shown_data_path().parent().map(|p| p.to_path_buf()).unwrap_or_default();
            ui.label(muted(format!("QuietFlow {} · data in {}", env!("CARGO_PKG_VERSION"), short_path(&data))).size(12.5));
        });
        let _ = ctx;
    }

    // ================================================================ First start

    pub(crate) fn onboarding(&mut self, ctx: &egui::Context) {
        let onboarded = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.onboarded;
        if onboarded {
            return;
        }
        let mut finish = false;
        let mut changed = false;
        let steps = ["Language", "Speech", "AI cleanup", "Shortcut", "Try it"];
        let step = self.onboarding_step.min(steps.len() - 1);
        egui::Window::new(RichText::new("Welcome to QuietFlow").strong().size(18.0))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([540.0, 0.0])
            .frame(Frame::window(&ctx.style()).rounding(Rounding::same(16.0)).inner_margin(Margin::same(22.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (i, s) in steps.iter().enumerate() {
                        let c = if i == step { ink() } else if i < step { good() } else { muted_c() };
                        ui.label(RichText::new(format!("{}. {s}", i + 1)).size(12.5).color(c).strong());
                    }
                });
                ui.separator();
                match step {
                    0 => {
                        ui.label(RichText::new("Which language do you speak most?").size(16.0).color(ink()));
                        ui.label(muted("You can add more later; QuietFlow can also detect it."));
                        egui::ComboBox::from_id_salt("onb_lang").width(260.0).selected_text(crate::languages::name(&self.onboarding_lang)).show_ui(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                                for (code, name) in crate::languages::LANGUAGES {
                                    ui.selectable_value(&mut self.onboarding_lang, code.to_string(), *name);
                                }
                            });
                        });
                    }
                    1 => {
                        let st = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
                        ui.label(RichText::new("Speech to text").size(16.0).color(ink()));
                        if st.speech.preset == "local_whisper" {
                            let chosen = st.speech.model.clone();
                            let file = crate::local_whisper::model_file(&chosen);
                            if crate::local_whisper::installed_with(&chosen) {
                                ui.label(RichText::new("✔ Whisper is ready on this PC. Nothing you say leaves it.").color(good()));
                            } else {
                                let mb = crate::local_whisper::catalogue(&file).map(|m| m.mb).unwrap_or(142);
                                ui.label(muted(format!("QuietFlow uses Whisper, free and private on this PC. It needs a one-time download ({file}, about {mb} MB).")));
                                if dark_button(ui, "Download").clicked() {
                                    let (slot, c2) = (self.speech_test.clone(), ctx.clone());
                                    *slot.lock().unwrap() = Some((true, "Starting the download…".into()));
                                    std::thread::spawn(move || {
                                        let (s2, c3) = (slot.clone(), c2.clone());
                                        let r = crate::local_whisper::install_with(&chosen, &move |m| {
                                            *s2.lock().unwrap() = Some((true, m));
                                            c3.request_repaint();
                                        });
                                        *slot.lock().unwrap() = Some(match r {
                                            Ok(()) => (true, "✔ Whisper is ready".into()),
                                            Err(e) => (false, e),
                                        });
                                        c2.request_repaint();
                                    });
                                }
                            }
                            status_line(ui, &self.speech_test);
                        } else {
                            ui.label(muted(format!("Using {}. You can change it in Settings → Speech.", store::SPEECH_PRESETS.iter().find(|p| p.0 == st.speech.preset).map(|p| p.1).unwrap_or("your service"))));
                        }
                    }
                    2 => {
                        ui.label(RichText::new("AI cleanup (optional)").size(16.0).color(ink()));
                        ui.label(muted("An AI adds punctuation, removes filler words and keeps your corrections. Without one, QuietFlow still tidies the basics itself."));
                        let mut cfg = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.cleanup.clone();
                        if local_quick_setup(ui, ctx, &self.local_found, &mut self.local_scan_started, &mut cfg, &self.store, &self.models) {
                            self.store.lock().unwrap().settings.cleanup = cfg.clone();
                            changed = true;
                        }
                        let name = store::CLEANUP_PRESETS.iter().find(|p| p.0 == cfg.preset).map(|p| p.1).unwrap_or("Custom");
                        ui.label(muted(format!("Now: {name}. Claude, ChatGPT and other services are in Settings → AI cleanup.")).size(12.5));
                    }
                    3 => {
                        ui.label(RichText::new("Your talk shortcut").size(16.0).color(ink()));
                        ui.label(muted("Hold these keys anywhere, talk, and let go. Your words appear where the cursor is."));
                        let current = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.ptt_combo;
                        ui.horizontal_wrapped(|ui| {
                            for (id, label, _) in hotkey::combos() {
                                if ui.selectable_label(current == id, label).clicked() {
                                    self.store.lock().unwrap().settings.ptt_combo = id;
                                    changed = true;
                                }
                            }
                        });
                    }
                    _ => {
                        let combo = self.ptt_label();
                        ui.label(RichText::new("Try it").size(16.0).color(ink()));
                        ui.label(muted(format!("Click in the box, hold {combo}, say a sentence, and let go.")));
                        let id = egui::Id::new("onb_try");
                        let mut t: String = ctx.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
                        ui.add(egui::TextEdit::multiline(&mut t).desired_rows(3).desired_width(f32::INFINITY).hint_text("Click here, hold the keys and talk…"));
                        ctx.data_mut(|d| d.insert_temp(id, t));
                        let done = self.store.lock().unwrap_or_else(|e| e.into_inner()).history.len() > self.onboarding_start_count;
                        if done {
                            ui.label(RichText::new("✔ It works! That's all there is to it.").color(good()).strong());
                        }
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(muted("Skip setup")).frame(false)).clicked() {
                        finish = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let last = step == steps.len() - 1;
                        if dark_button(ui, if last { "Finish" } else { "Next" }).clicked() {
                            if step == 0 {
                                let lang = self.onboarding_lang.clone();
                                let mut s = self.store.lock().unwrap();
                                if !s.settings.languages.contains(&lang) {
                                    s.settings.languages.insert(0, lang.clone());
                                }
                                s.settings.language = lang.clone();
                                // English-only models can't hear other languages.
                                if s.settings.speech.preset == "local_whisper" && lang != "en" && crate::local_whisper::english_only(&s.settings.speech.model) {
                                    s.settings.speech.model = crate::languages::model_for(&lang).to_string();
                                }
                                changed = true;
                            }
                            if last {
                                finish = true;
                            } else {
                                self.onboarding_step = step + 1;
                            }
                        }
                        if step > 0 && ui.button("Back").clicked() {
                            self.onboarding_step = step - 1;
                        }
                    });
                });
            });
        if finish {
            self.store.lock().unwrap().settings.onboarded = true;
            changed = true;
        }
        if changed {
            self.mark();
        }
        let _ = info_bg;
    }
}

fn fmt_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn fmt_minutes(m: f32) -> String {
    if m >= 90.0 {
        format!("{:.1} h", m / 60.0)
    } else {
        format!("{:.0} min", m)
    }
}

/// The last 20 weeks, one square a day, darker for more words.
fn activity_map(ui: &mut egui::Ui, by_day: &HashMap<chrono::NaiveDate, usize>, today: chrono::NaiveDate) {
    let weeks = 20;
    let cell = 13.0;
    let gap = 3.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(weeks as f32 * (cell + gap), 7.0 * (cell + gap)), egui::Sense::hover());
    let start = today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64 + (weeks as i64 - 1) * 7);
    let max = by_day.values().copied().max().unwrap_or(1).max(1) as f32;
    let p = ui.painter();
    let mut hovered = None;
    for w in 0..weeks {
        for d in 0..7 {
            let day = start + chrono::Duration::days(w * 7 + d);
            if day > today {
                continue;
            }
            let r = egui::Rect::from_min_size(rect.min + Vec2::new(w as f32 * (cell + gap), d as f32 * (cell + gap)), Vec2::splat(cell));
            let n = by_day.get(&day).copied().unwrap_or(0);
            let c = if n == 0 {
                soft()
            } else {
                let t = 0.3 + 0.7 * (n as f32 / max).sqrt();
                let a = accent();
                Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), (t * 255.0) as u8)
            };
            p.rect_filled(r, Rounding::same(3.0), c);
            if resp.hover_pos().map(|h| r.contains(h)).unwrap_or(false) {
                hovered = Some((day, n));
            }
        }
    }
    if let Some((day, n)) = hovered {
        resp.on_hover_text(format!("{}: {} words", day.format("%-d %b"), n));
    }
}

/// Transcribe one file and save the result beside it; returns the saved file.
fn transcribe_one(st: &store::Settings, dict: &[String], path: &std::path::Path, fmt: &str) -> Result<std::path::PathBuf, String> {
    if !path.exists() {
        return Err("File not found".into());
    }
    let ext = match fmt {
        "srt" => "srt",
        "vtt" => "vtt",
        _ => "txt",
    };
    let local = st.speech.preset == "local_whisper" && crate::local_whisper::program_path().is_some();
    let text = if local {
        let model = if st.meeting_model.is_empty() { st.speech.model.clone() } else { st.meeting_model.clone() };
        let o = crate::local_whisper::Opts {
            language: st.language.clone(),
            model,
            translate: st.translate_english,
            prompt: dict.iter().take(40).cloned().collect::<Vec<_>>().join(", "),
            threads: st.whisper_threads,
            gpu: st.whisper_gpu,
            ..Default::default()
        };
        crate::local_whisper::transcribe_file(path, &o, if ext == "txt" { "text" } else { ext })?
    } else {
        if ext != "txt" {
            return Err("Captions need Whisper on this PC (Settings → Speech).".into());
        }
        let wav = crate::local_whisper::to_wav(path)?;
        let (pcm, rate) = crate::audio::read_wav(&wav)?;
        let pcm = crate::audio::resample_16k(&pcm, rate);
        crate::controller::recognise(st, dict, &pcm)?.0
    };
    let mut out = path.with_extension(ext);
    if out.exists() {
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        out = path.with_file_name(format!("{stem} (QuietFlow).{ext}"));
    }
    std::fs::write(&out, text).map_err(|e| e.to_string())?;
    Ok(out)
}
