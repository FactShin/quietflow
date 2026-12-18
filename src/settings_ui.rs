//! Settings, in tabs (General, Speech, AI cleanup, Code, Integrations, System, Privacy), with a
//! search box that finds a setting in any of them.

use crate::hotkey;
use crate::providers;
use crate::store::{self, Store, CLEANUP_PRESETS, SPEECH_PRESETS, SPEEDS};
use crate::theme::{accent, bad, good, ink};
use crate::ui::*;
use eframe::egui::{self, RichText};
use std::time::Instant;

/// Every settings section, in the order it is shown: (tab, id, words it can be found by).
const SECTIONS: &[(SettingsTab, &str, &str)] = &[
    (SettingsTab::General, "theme", "appearance theme dark light system look"),
    (SettingsTab::General, "languages", "language languages speak translate english detect"),
    (SettingsTab::General, "microphone", "microphone mic input device system default ranked fallback backup"),
    (SettingsTab::General, "shortcuts", "keyboard shortcut shortcuts hotkey test keys hold tap double hands-free voice edit ask paste copy before after rewrite pause language bookmark record mouse"),
    (SettingsTab::General, "recording", "recording length limit maximum minimum mute space thinking wake write for me"),
    (SettingsTab::Speech, "speech", "speech to text whisper model transcribe transcription download gpu nvidia hugging face folder groq openai deepgram elevenlabs voxtral remote pair server local fallback speed fast faster loaded ready memory"),
    (SettingsTab::Cleanup, "cleanup", "ai cleanup claude chatgpt codex openai gpt astra 6.3 sol 6.2 luna terra 6.1 fable opus sonnet haiku gemini cloud grok ollama lm studio model speed fast faster slow quick wait limit skip thinking reasoning test sample key provider tidy"),
    (SettingsTab::Cleanup, "testset", "test set score corrections benchmark"),
    (SettingsTab::Coding, "code", "coding variables names camel snake case symbols file mention mentions cursor windsurf developer vocabulary"),
    (SettingsTab::Connections, "mcp", "integrations mcp connect claude code desktop codex cursor openclaw agent hook skill write access program"),
    (SettingsTab::Connections, "api", "api local token http events webhook program hook script cli"),
    (SettingsTab::Connections, "server", "server lan network pair pairing other computer tailscale devices"),
    (SettingsTab::Connections, "assistant", "assistant ask name reply read aloud speak memory web search duckduckgo brave tavily searxng reminders"),
    (SettingsTab::Connections, "meetings", "meeting notes template summary system audio call detection consent recording"),
    (SettingsTab::System, "startup", "start-up startup start launch login sign in minimized tray close background"),
    (SettingsTab::System, "bar", "bar overlay floating position top bottom size small large screen"),
    (SettingsTab::System, "sound", "sound sounds volume start stop tones mute lower reduce audio silence trim boost whisper quiet notices notifications pop-up"),
    (SettingsTab::System, "typing", "typing paste type copy clipboard restore enter smart spacing pictures read inline commands send live preview"),
    (SettingsTab::Privacy, "history", "history save nothing keep retention days audio budget privacy clear export"),
    (SettingsTab::Privacy, "security", "encrypt password lockdown keychain keys access log policy"),
    (SettingsTab::Privacy, "logs", "logs debug report problem verbose"),
    (SettingsTab::Privacy, "updates", "update updates github release beta stable checksum"),
];

impl QuietApp {
    pub(crate) fn show_section(&self, id: &str) -> bool {
        let Some((tab, _, words)) = SECTIONS.iter().find(|s| s.1 == id) else { return false };
        let q = self.settings_search.trim().to_lowercase();
        if q.is_empty() {
            *tab == self.settings_tab
        } else {
            q.split_whitespace().all(|w| words.contains(w) || id.contains(w))
        }
    }

    pub(crate) fn settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Settings").size(28.0).strong().color(ink()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.settings_search).hint_text("🔍 Search settings").desired_width(240.0));
            });
        });
        ui.add_space(6.0);
        if self.settings_search.trim().is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (tab, label) in [
                    (SettingsTab::General, "General"),
                    (SettingsTab::Speech, "Speech"),
                    (SettingsTab::Cleanup, "AI cleanup"),
                    (SettingsTab::Coding, "Code"),
                    (SettingsTab::Connections, "Integrations"),
                    (SettingsTab::System, "System"),
                    (SettingsTab::Privacy, "Privacy"),
                ] {
                    let sel = self.settings_tab == tab;
                    let rt = RichText::new(label).color(if sel { ink() } else { muted_c() });
                    if ui.add(egui::SelectableLabel::new(sel, if sel { rt.strong() } else { rt })).clicked() {
                        self.settings_tab = tab;
                    }
                }
            });
            ui.add_space(10.0);
        } else if !SECTIONS.iter().any(|s| self.show_section(s.1)) {
            ui.label(muted("No setting matches that. Try another word."));
        }
        let sections: Vec<&str> = SECTIONS.iter().map(|s| s.1).filter(|id| self.show_section(id)).collect();
        for id in sections {
            match id {
                "shortcuts" => self.s_shortcuts(ui),
                "recording" => self.s_recording(ui),
                "microphone" => self.s_microphone(ui),
                "languages" => self.s_languages(ui),
                "theme" => self.s_theme(ui),
                "startup" => self.s_startup(ui),
                "bar" => self.s_bar(ui),
                "sound" => self.s_sound(ui),
                "typing" => self.s_typing(ui),
                "speech" => self.s_speech(ui, ctx),
                "cleanup" => self.s_cleanup(ui, ctx),
                "testset" => self.s_testset(ui, ctx),
                "code" => self.s_coding(ui),
                "mcp" => self.s_mcp(ui, ctx),
                "api" => self.s_api(ui, ctx),
                "server" => self.s_server(ui, ctx),
                "assistant" => self.s_assistant(ui),
                "meetings" => self.s_meetings(ui),
                "history" => self.s_history(ui),
                "security" => self.s_security(ui),
                "logs" => self.s_logs(ui),
                "updates" => self.s_updates(ui, ctx),
                _ => {}
            }
            ui.add_space(12.0);
        }
    }

    // ------------------------------------------------------------ General

    fn s_shortcuts(&mut self, ui: &mut egui::Ui) {
        let mut st = self.store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
        let mut changed = false;
        card(ui, |ui| {
            heading(ui, "Keyboard shortcuts");
            ui.label(muted("Hold the talk keys in any app to dictate. To set a shortcut, press Record keys and then the keys you want; it works right away. Esc cancels a recording (and does nothing the rest of the time)."));
            ui.add_space(4.0);
            ui.label(RichText::new("Hold to talk").strong().color(ink()));
            ui.horizontal_wrapped(|ui| {
                for (id, label, keys) in hotkey::combos() {
                    if ui.selectable_label(st.ptt_combo == id, label).clicked() {
                        self.capturing = None;
                        self.capture_msg = None;
                        let others = self.all_shortcuts().into_iter().skip(1).collect::<Vec<_>>();
                        match hotkey::check_chord(&keys, &others) {
                            Ok(()) => {
                                st.ptt_combo = id;
                                changed = true;
                            }
                            Err(e) => self.capture_msg = Some(("test".into(), false, e)),
                        }
                    }
                }
                if ui.selectable_label(st.ptt_combo == hotkey::CUSTOM_COMBO, "Your own…").clicked() {
                    self.capturing = None;
                    self.capture_msg = None;
                    if st.ptt_keys.is_empty() {
                        st.ptt_keys = hotkey::ptt_keys(&st);
                    }
                    st.ptt_combo = hotkey::CUSTOM_COMBO;
                    changed = true;
                }
            });
            if st.ptt_combo == hotkey::CUSTOM_COMBO {
                let mut k = st.ptt_keys.clone();
                if self.shortcut_row(ui, "ptt", "Your hold-to-talk keys", &mut k, false) {
                    st.ptt_keys = k;
                    changed = true;
                }
            }
            self.test_shortcut(ui, &st);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("The talk key"));
                for (id, label) in [("hold", "hold to talk"), ("hold_or_tap", "hold to talk, or tap to start and tap to stop"), ("double_tap", "double-tap for hands-free (a quick third tap cancels)")] {
                    if ui.selectable_label(st.press_mode == id, label).clicked() {
                        st.press_mode = id.into();
                        changed = true;
                    }
                }
            });
            ui.separator();
            let rows: Vec<(&str, &str, fn(&mut store::Settings) -> &mut Vec<i32>)> = vec![
                ("command", "Voice edit: rewrite or write (hold)", |s| &mut s.command_keys),
                ("ask", "Ask the assistant (hold)", |s| &mut s.ask_keys),
                ("cleanup", "Dictate with AI cleanup (hold)", |s| &mut s.cleanup_keys),
                ("scratch", "Dictate into the Notepad (hold)", |s| &mut s.scratch_keys),
                ("handsfree", "Start or stop hands-free (tap)", |s| &mut s.handsfree_keys),
                ("paste_last", "Paste the last result again", |s| &mut s.paste_last_keys),
                ("copy_last", "Copy the last result", |s| &mut s.copy_last_keys),
                ("paste_raw", "Paste what you said, before cleanup", |s| &mut s.paste_raw_keys),
                ("before_after", "Before and after (what was said, what was typed)", |s| &mut s.before_after_keys),
                ("pause", "Pause or resume QuietFlow", |s| &mut s.pause_keys),
                ("language", "Switch speech language", |s| &mut s.language_keys),
                ("bookmark", "Bookmark a moment in a meeting", |s| &mut s.bookmark_keys),
            ];
            for (slot, label, get) in rows {
                let mut k = get(&mut st).clone();
                if self.shortcut_row(ui, slot, label, &mut k, true) {
                    *get(&mut st) = k;
                    changed = true;
                }
            }
            ui.label(muted("Each rewrite gets its keys on the Rewrites page. On Windows, a tap shortcut with a letter or number doesn't also reach the app you're in.").size(12.5));
        });
        if changed {
            self.store.lock().unwrap().settings = st;
            self.mark();
        }
    }

    fn test_shortcut(&mut self, ui: &mut egui::Ui, st: &store::Settings) {
        let label = hotkey::ptt_label(st);
        ui.horizontal_wrapped(|ui| {
            let test = self.capturing.as_mut().filter(|(slot, _)| slot == "test");
            if let Some((_, capture)) = test {
                let keys = capture.tick();
                let detected = capture.detected();
                let held = capture.held();
                let released = capture.released();
                if detected && released {
                    self.capture_msg = Some(("test".into(), true, format!("Detected {label}. The microphone stayed off.")));
                    self.capturing = None;
                } else if released && (keys.is_some() || capture.elapsed().as_secs() >= 10) {
                    let seen = keys.map(|k| format!("Received {}.", hotkey::chord_name(&k))).unwrap_or_else(|| "No keys detected.".into());
                    self.capture_msg = Some(("test".into(), false, format!("{seen} Try {label} again or select F9 above.")));
                    self.capturing = None;
                } else {
                    let help = if released { format!("Hold {label}, then release. Microphone off.") } else { format!("Holding {held}") };
                    ui.label(RichText::new(help).color(accent()).strong());
                    if ui.small_button("Cancel").clicked() {
                        self.capturing = None;
                    }
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
                    return;
                }
            }
            if ui.add_enabled(!st.paused, egui::Button::new("Test shortcut")).clicked() {
                self.capturing = Some(("test".into(), hotkey::Capture::new()));
                self.capture_msg = None;
            }
            if let Some((_, ok, msg)) = self.capture_msg.as_ref().filter(|(slot, _, _)| slot == "test") {
                ui.label(RichText::new(msg).color(if *ok { good() } else { bad() }).size(12.5));
            } else {
                ui.label(muted(if st.paused { "Resume QuietFlow to test." } else { "Check your talk keys without recording audio." }).size(12.5));
            }
        });
    }

    fn s_recording(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Recording");
            ui.horizontal(|ui| {
                ui.label(muted("Longest recording"));
                changed |= ui.add(egui::DragValue::new(&mut s.max_minutes).range(0..=240).suffix(" min")).changed();
                ui.label(muted(if s.max_minutes == 0 { "no limit" } else { "a warning shows 30 seconds before it stops" }).size(12.5));
            });
            ui.horizontal(|ui| {
                ui.label(muted("Ignore presses shorter than"));
                changed |= ui.add(egui::DragValue::new(&mut s.min_ms).range(100..=2000).suffix(" ms")).changed();
            });
            changed |= toggle_row(ui, "Hold Space to mute while thinking", "In hands-free dictation the microphone records silence while you hold Space.", &mut s.space_mute);
            changed |= toggle_row(ui, "“Write for me…”", "Start a dictation with “write for me” and describe what you want: QuietFlow writes it.", &mut s.wake_phrase);
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_microphone(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mics = self.mics.clone();
        let mut refresh = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Microphone");
            ui.horizontal(|ui| {
                // Demo mode never names this computer's own microphones.
                let current = if store::is_demo() {
                    DEMO_MIC.to_string()
                } else if s.mic.is_empty() {
                    format!("System default ({})", audio_default())
                } else {
                    s.mic.clone()
                };
                // A long device name is cut with "…", so the box and Refresh stay inside the card.
                let width = (ui.available_width() - 100.0).max(200.0);
                ui.allocate_ui_with_layout(egui::Vec2::new(width, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_max_width(width);
                    egui::ComboBox::from_id_salt("mic").width(width.min(380.0)).truncate().selected_text(current).show_ui(ui, |ui| {
                        if ui.selectable_label(s.mic.is_empty(), "System default").clicked() {
                            s.mic.clear();
                            changed = true;
                        }
                        for m in &mics {
                            if ui.selectable_label(&s.mic == m, m).clicked() {
                                s.mic = m.clone();
                                changed = true;
                            }
                        }
                    });
                });
                if ui.button("Refresh").clicked() {
                    refresh = true;
                }
            });
            ui.label(muted("Backups, in order: when your first choice isn't plugged in, the next one is used.").size(12.5));
            let mut remove = None;
            let mut up = None;
            for (i, m) in s.mic_order.iter().enumerate() {
                ui.horizontal(|ui| {
                    let present = mics.contains(m);
                    dot(ui, if present { good() } else { muted_c() });
                    ui.label(RichText::new(format!("{}. {m}", i + 2)).color(ink()));
                    if i > 0 && ui.small_button("Move up").clicked() {
                        up = Some(i);
                    }
                    if x_button(ui).on_hover_text("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = up {
                s.mic_order.swap(i, i - 1);
                changed = true;
            }
            if let Some(i) = remove {
                s.mic_order.remove(i);
                changed = true;
            }
            let addable: Vec<String> = mics.iter().filter(|m| **m != s.mic && !s.mic_order.contains(m)).cloned().collect();
            egui::ComboBox::from_id_salt("mic_add").width(300.0).selected_text("Add a backup microphone…").show_ui(ui, |ui| {
                for m in addable {
                    if ui.selectable_label(false, &m).clicked() {
                        s.mic_order.push(m);
                        changed = true;
                    }
                }
            });
        });
        drop(store);
        if refresh {
            self.mics = mic_names();
        }
        if changed {
            self.mark();
        }
    }

    fn s_languages(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Languages I speak");
            ui.label(muted("The languages you speak. The language shortcut switches between them (and “detect automatically”). English-only Whisper models always hear English."));
            ui.horizontal_wrapped(|ui| {
                let mut remove = None;
                for (i, l) in s.languages.iter().enumerate() {
                    if chip(ui, crate::languages::name(l)) {
                        remove = Some(i);
                    }
                }
                if let Some(i) = remove {
                    let l = s.languages.remove(i);
                    if s.language == l {
                        s.language.clear();
                    }
                    changed = true;
                }
                egui::ComboBox::from_id_salt("lang_add").selected_text("Add…").show_ui(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for (code, name) in crate::languages::LANGUAGES {
                            if !s.languages.iter().any(|x| x == code) && ui.selectable_label(false, *name).clicked() {
                                s.languages.push(code.to_string());
                                changed = true;
                            }
                        }
                    });
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("Listening for"));
                if ui.selectable_label(s.language.is_empty(), "detect automatically").clicked() {
                    s.language.clear();
                    changed = true;
                }
                for l in s.languages.clone() {
                    if ui.selectable_label(s.language == l, crate::languages::name(&l)).clicked() {
                        s.language = l;
                        changed = true;
                    }
                }
            });
            changed |= toggle_row(ui, "Turn any language into English", "Speak in any language; the text comes out in English (Whisper's translation).", &mut s.translate_english);
            ui.label(muted("To write in a language other than the one you speak, see Tone → Write the result in.").size(12.5));
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_theme(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    heading(ui, "Appearance");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for (id, label) in [("dark", "🌙 Dark"), ("light", "☀ Light"), ("system", "Follow the system")] {
                            if ui.selectable_label(store.settings.theme == id, label).clicked() {
                                store.settings.theme = id.into();
                                changed = true;
                            }
                        }
                    });
                });
            });
        }
        if changed {
            self.mark();
        }
    }

    // ------------------------------------------------------------ System

    fn s_startup(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut msg: Option<(bool, String)> = None;
        let (at_login, everyone) = crate::system::launch_at_login();
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Start-up");
            let mut on = at_login;
            if toggle_row(ui, "Start QuietFlow when I sign in", if everyone { "Set for everyone on this computer by the installer." } else { "" }, &mut on) {
                s.launch_at_login = on;
                msg = Some(match crate::system::set_launch_at_login(on) {
                    Ok(()) => (true, if on { "✔ QuietFlow starts when you sign in.".into() } else { "✔ QuietFlow no longer starts when you sign in.".into() }),
                    Err(e) => (false, e),
                });
                changed = true;
            }
            changed |= toggle_row(ui, "Start minimized", "Open in the background when QuietFlow starts.", &mut s.start_minimized);
            if cfg!(windows) {
                changed |= toggle_row(ui, "Icon in the system tray", "Open, start or stop dictation, pause, or quit from the tray (takes effect at the next start).", &mut s.tray_icon);
                changed |= toggle_row(ui, "Closing the window keeps QuietFlow running", "It stays in the tray; quit from the tray icon.", &mut s.close_to_tray);
            }
        });
        drop(store);
        if let Some(m) = msg {
            *self.misc.lock().unwrap() = Some(m);
        }
        status_line(ui, &self.misc);
        if changed {
            self.mark();
        }
    }

    fn s_bar(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let combo = self.ptt_label();
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Floating bar");
            changed |= toggle_row(ui, "Keep the bar on screen", "A small handle you can hover and click to dictate. While recording it always shows.", &mut s.show_bar);
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("Where"));
                for (id, label) in [("bottom", "bottom of the screen"), ("top", "top of the screen"), ("none", "nowhere (no bar at all)")] {
                    if ui.selectable_label(s.bar_position == id, label).clicked() {
                        s.bar_position = id.into();
                        changed = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("Size"));
                for (id, label) in [("small", "small"), ("medium", "medium"), ("large", "large")] {
                    if ui.selectable_label(s.bar_size == id, label).clicked() {
                        s.bar_size = id.into();
                        changed = true;
                    }
                }
            });
            changed |= toggle_row(ui, "Show the words while you talk", "Live words in the bar (Whisper on this PC; uses a little more processor).", &mut s.live_preview);
            egui::CollapsingHeader::new(muted("See how the bar looks")).show(ui, |ui| bar_preview(ui, &combo));
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_sound(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Sounds and volume");
            changed |= toggle_row(ui, "Start and stop sounds", "A soft sound when recording starts and stops, and for reminders.", &mut s.tones_on);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("While I dictate, other sound is").color(ink()));
                for (id, label) in [("off", "left alone"), ("reduce", "turned down"), ("mute", "muted")] {
                    if ui.selectable_label(s.duck == id, label).clicked() {
                        s.duck = id.into();
                        changed = true;
                    }
                }
            });
            ui.label(muted("Put back exactly as it was when the recording ends.").size(12.5));
            changed |= toggle_row(ui, "Trim silence", "Silence before and after you speak, and long pauses, aren't sent to the speech engine.", &mut s.trim_silence);
            changed |= toggle_row(ui, "Boost quiet or whispered speech", "Quiet recordings are made louder before recognition.", &mut s.boost_quiet);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Hands-free stops after silence").color(ink()));
                changed |= ui.add(egui::DragValue::new(&mut s.silence_stop_secs).range(0.0..=30.0).speed(0.5).suffix(" s")).changed();
                ui.label(muted(if s.silence_stop_secs == 0.0 { "never (stop it yourself)" } else { "of quiet after you've spoken" }).size(12.5));
            });
            changed |= toggle_row(ui, "Pop-up notices", "Small notes in the corner of the window: reminders, finished meetings, tips.", &mut s.toasts);
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_typing(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Typing the result");
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("How").color(ink()));
                for (id, label) in [("paste", "paste it"), ("type", "type it key by key"), ("copy", "only copy it")] {
                    if ui.selectable_label(s.output_method == id, label).clicked() {
                        s.output_method = id.into();
                        s.auto_paste = id != "copy";
                        changed = true;
                    }
                }
            });
            ui.label(muted("Typing key by key works in apps that don't take pastes; it is slower for long text.").size(12.5));
            changed |= toggle_row(ui, "Put back what was on my clipboard", "Turn off to leave your dictation on the clipboard.", &mut s.restore_clipboard);
            if cfg!(windows) {
                changed |= toggle_row(ui, "Keep pictures and files on the clipboard too", "Everything you had copied comes back, not only text.", &mut s.keep_rich_clipboard);
            }
            ui.horizontal(|ui| {
                ui.label(muted("Put the clipboard back after"));
                changed |= ui.add(egui::DragValue::new(&mut s.restore_ms).range(100..=5000).suffix(" ms")).changed();
            });
            changed |= toggle_row(ui, "Press Enter after typing", "Everywhere (or per app in Tone → Rules). Saying “send” at the end also presses Enter.", &mut s.auto_enter);
            changed |= toggle_row(ui, "Smart spacing", "A dictation right after another one in the same place starts with a space.", &mut s.smart_spacing);
            changed |= toggle_row(ui, "Voice commands while dictating", "“new line”, “new paragraph”, “scratch that” (removes the sentence before it), “send” at the end.", &mut s.inline_commands);
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    // ------------------------------------------------------------ Speech

    fn s_speech(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        card(ui, |ui| {
            heading(ui, "Speech to text");
            ui.label(muted(
                "Turns your voice into words. ChatGPT and Claude subscriptions can't be used for this part (they don't offer it \
                 to other apps), so the easiest choice is the free Whisper that runs on this PC.",
            ));
            ui.add_space(4.0);
            changed |= preset_picker(ui, "speech_preset", &mut store.settings.speech, SPEECH_PRESETS, true);
            let s = &mut store.settings;
            match s.speech.preset.as_str() {
                "local_whisper" => {
                    changed |= model_picker(ui, "speech_models", &mut s.speech, true, &self.models, ctx, "ggml-base.en.bin (default)");
                    let chosen = s.speech.model.clone();
                    let file = crate::local_whisper::model_file(&chosen);
                    if let Some(m) = crate::local_whisper::catalogue(&file) {
                        ui.label(muted(format!("{} · {} MB download · needs about {:.1} GB of memory · from {} · licence {}", m.label, m.mb, m.mem_mb as f32 / 1024.0, m.publisher, m.license)).size(12.5));
                    }
                    if crate::local_whisper::installed_with(&chosen) {
                        ui.label(RichText::new("✔ Whisper and this model are ready. Nothing leaves this PC.").color(good()));
                    } else {
                        let size = crate::local_whisper::catalogue(&file).map(|m| m.mb).unwrap_or(142);
                        ui.label(muted(format!("Needs a one-time download: {file}, about {size} MB. It continues if interrupted and is checked when done.")));
                        let busy = matches!(&*self.speech_test.lock().unwrap(), Some((true, m)) if m.ends_with('…') || m.starts_with("Downloading") || m.starts_with("Continuing"));
                        if !busy && dark_button(ui, "Download").clicked() {
                            let (slot, cache, c2) = (self.speech_test.clone(), self.models.clone(), ctx.clone());
                            *slot.lock().unwrap() = Some((true, "Finding the latest Whisper program…".into()));
                            std::thread::spawn(move || {
                                let (s2, c3) = (slot.clone(), c2.clone());
                                let r = crate::local_whisper::install_with(&chosen, &move |m| {
                                    *s2.lock().unwrap() = Some((true, m));
                                    c3.request_repaint();
                                });
                                *slot.lock().unwrap() = Some(match r {
                                    Ok(()) => (true, "✔ Whisper is ready on this PC".into()),
                                    Err(e) => (false, e),
                                });
                                cache.lock().unwrap().retain(|k, _| !k.speech);
                                c2.request_repaint();
                            });
                        }
                    }
                    ui.label(muted("Tiny and Base are quickest. Small, Medium and Large are more accurate but slower on a laptop; “compressed” ones are smaller with almost the same accuracy.").size(12.5));
                    egui::CollapsingHeader::new(RichText::new("More: graphics card, speed, your own model files").color(ink())).id_salt("whisper_more").show(ui, |ui| {
                        if crate::local_whisper::has_nvidia() {
                            changed |= toggle_row(ui, "Use the NVIDIA graphics card", "Much faster on big models. It runs on its own and falls back to the processor if it fails.", &mut s.whisper_gpu);
                            if crate::local_whisper::gpu_program_path().is_none() && ui.button("Download the NVIDIA version (about 500 MB)").clicked() {
                                let (slot, c2) = (self.speech_test.clone(), ctx.clone());
                                std::thread::spawn(move || {
                                    let (s2, c3) = (slot.clone(), c2.clone());
                                    let r = crate::local_whisper::install_gpu(&move |m| {
                                        *s2.lock().unwrap() = Some((true, m));
                                        c3.request_repaint();
                                    });
                                    if let Err(e) = r {
                                        *slot.lock().unwrap() = Some((false, e));
                                    }
                                    c2.request_repaint();
                                });
                            }
                        } else {
                            ui.label(muted("Runs on the processor (no NVIDIA graphics card found).").size(12.5));
                        }
                        ui.horizontal(|ui| {
                            ui.label(muted("Processor threads"));
                            changed |= ui.add(egui::DragValue::new(&mut s.whisper_threads).range(0..=32)).changed();
                            ui.label(muted("0 = automatic").size(12.5));
                        });
                        changed |= toggle_row(
                            ui,
                            "Keep the speech model ready",
                            "Whisper stays loaded between dictations, so your words come back sooner. Uses memory while QuietFlow runs (about the model's size).",
                            &mut s.keep_whisper_loaded,
                        );
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.hf_spec).hint_text("Hugging Face: owner/repo/file.bin or its address").desired_width(340.0));
                            if ui.button("Add").clicked() && !self.hf_spec.trim().is_empty() {
                                let (slot, spec, cache, c2) = (self.speech_test.clone(), self.hf_spec.clone(), self.models.clone(), ctx.clone());
                                std::thread::spawn(move || {
                                    let s2 = slot.clone();
                                    let r = crate::local_whisper::add_from_hugging_face(&spec, &move |m| *s2.lock().unwrap() = Some((true, m)));
                                    *slot.lock().unwrap() = Some(match r {
                                        Ok(f) => (true, format!("✔ {f} added. Pick it under Model.")),
                                        Err(e) => (false, e),
                                    });
                                    cache.lock().unwrap().clear();
                                    c2.request_repaint();
                                });
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.model_file_path).hint_text("A model file on this PC (path), for networks that block downloads").desired_width(340.0));
                            if ui.button("Use this file").clicked() {
                                let p = std::path::PathBuf::from(self.model_file_path.trim().trim_matches('"'));
                                *self.speech_test.lock().unwrap() = Some(match crate::local_whisper::use_model_file(&p) {
                                    Ok(name) => {
                                        s.speech.model = name.clone();
                                        changed = true;
                                        self.models.lock().unwrap().clear();
                                        (true, format!("✔ Using {name}"))
                                    }
                                    Err(e) => (false, e),
                                });
                            }
                        });
                        changed |= field_row(ui, "Models folder", &mut s.models_folder, false, "a folder of .bin files, used where it is");
                        ui.label(muted("Model files in this folder (or dropped into QuietFlow's own) appear in the Model list automatically.").size(12.5));
                    });
                }
                "remote" => {
                    ui.label(muted("Use the speech engine of another computer running QuietFlow, on your network or over Tailscale. On that computer: Settings → Integrations → Share this computer's speech engine, then make a pairing code.").size(12.5));
                    if s.speech.api_key.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.pair_addr).hint_text("its address, e.g. 192.168.1.20:47811").desired_width(230.0));
                            ui.add(egui::TextEdit::singleline(&mut self.pair_code).hint_text("6-digit code").desired_width(90.0));
                            if dark_button(ui, "Pair").clicked() {
                                match crate::api::pair(self.pair_addr.trim(), self.pair_code.trim()) {
                                    Ok((name, token)) => {
                                        s.speech.base_url = self.pair_addr.trim().to_string();
                                        s.speech.api_key = token;
                                        changed = true;
                                        *self.speech_test.lock().unwrap() = Some((true, format!("✔ Paired with {name}. Recordings to it are encrypted.")));
                                    }
                                    Err(e) => *self.speech_test.lock().unwrap() = Some((false, e)),
                                }
                            }
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("✔ Paired with {}", s.speech.base_url)).color(good()));
                            if ui.small_button("Unpair").clicked() {
                                s.speech.api_key.clear();
                                changed = true;
                            }
                        });
                        changed |= model_picker(ui, "remote_models", &mut s.speech, true, &self.models, ctx, "its current model");
                        if !s.speech.model.is_empty() && ui.button("Use this model on that computer").clicked() {
                            let r = crate::api::remote_set_model(&s.speech, &s.speech.model);
                            *self.speech_test.lock().unwrap() = Some(match r {
                                Ok(()) => (true, "✔ Switched".into()),
                                Err(e) => (false, e),
                            });
                        }
                    }
                }
                "command" => {
                    changed |= field_row(ui, "Command", &mut s.speech.base_url, false, "whisper-cli -m model.bin -nt -np -f {file}");
                    ui.label(muted("{file} becomes a 16 kHz WAV recording. Whatever the command prints is used as the text. Any other speech engine (Parakeet, Moonshine…) can be used this way.").size(12.5));
                }
                _ => {
                    changed |= field_row(ui, "Address", &mut s.speech.base_url, false, "https://…/v1");
                    changed |= model_picker(ui, "speech_models", &mut s.speech, true, &self.models, ctx, "speech model ID");
                    ui.horizontal(|ui| {
                        changed |= field_row(ui, "API key", &mut s.speech.api_key, !self.show_speech_key, "not needed for local");
                        if ui.small_button(if self.show_speech_key { "Hide" } else { "Show" }).clicked() {
                            self.show_speech_key = !self.show_speech_key;
                        }
                        if let Some(page) = providers::key_page(&s.speech.preset) {
                            if ui.button("Get a key").clicked() {
                                crate::local_ai::open_url(page);
                            }
                        }
                    });
                    changed |= toggle_row(ui, "If this service fails, use Whisper on this PC", "When Whisper is downloaded here.", &mut s.local_fallback);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Test connection").clicked() {
                    let st = s.clone();
                    let dict = vec![];
                    run_test(&self.speech_test, ctx, move || {
                        let t0 = Instant::now();
                        crate::controller::recognise(&st, &dict, &vec![0.01f32; crate::audio::RATE as usize]).map(|_| format!("✔ Connected ({:.1}s)", t0.elapsed().as_secs_f32()))
                    });
                }
            });
            status_line(ui, &self.speech_test);
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    // ------------------------------------------------------------ AI cleanup

    fn s_cleanup(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        card(ui, |ui| {
            heading(ui, "AI cleanup");
            ui.label(muted(
                "An AI finishes the job: punctuation, filler words, tone and spoken corrections. QuietFlow first tidies what it \
                 can by itself; the AI only gets the text (never the recording), and if its answer adds words you didn't say \
                 or leaves out words you did, your own words are pasted instead.",
            ));
            ui.add_space(6.0);
            changed |= local_quick_setup(ui, ctx, &self.local_found, &mut self.local_scan_started, &mut store.settings.cleanup, &self.store, &self.models);
            ui.add_space(6.0);
            changed |= preset_picker(ui, "ai_preset", &mut store.settings.cleanup, CLEANUP_PRESETS, false);
            let s = &mut store.settings;
            if s.cleanup.preset != "off" {
                if let Some(prog) = crate::cli::cli_program(&s.cleanup.preset) {
                    match crate::cli::find_program(prog, &s.cleanup.base_url) {
                        // Demo mode doesn't show where programs are on this computer.
                        Some(_) if store::is_demo() => {
                            ui.label(RichText::new(format!("✔ Found the {prog} app")).color(good()).size(12.5));
                        }
                        Some(p) => {
                            ui.label(RichText::new(format!("✔ Found {}", short_path(&p))).color(good()).size(12.5));
                        }
                        None => {
                            ui.label(RichText::new(format!("Couldn't find the {prog} app. Install it, or type where it is below.")).color(bad()));
                        }
                    }
                    let how = match prog {
                        "claude" => "Uses your Claude plan through Claude Code. Update Claude Code for current models.",
                        "codex" => "Uses your ChatGPT plan through Codex. Update Codex and sign in for current models.",
                        _ => "Uses the account you signed in with in the Grok app. No API key needed.",
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(muted(how).size(12.5));
                        if ui.button("Sign in").on_hover_text("Opens the app's sign-in window").clicked() {
                            if let Err(e) = crate::cli::open_sign_in(&s.cleanup.preset, &s.cleanup.base_url) {
                                *self.ai_test.lock().unwrap() = Some((false, e));
                            }
                        }
                    });
                    changed |= field_row(ui, "Program", &mut s.cleanup.base_url, false, "blank = find it automatically");
                    changed |= model_picker(ui, "ai_models", &mut s.cleanup, false, &self.models, ctx, if prog == "claude" { "blank = haiku when Fastest" } else { "blank = the app's default" });
                    ui.label(muted("The app is started the moment you begin talking, so most of its start-up time is hidden.").size(12.5));
                } else if s.cleanup.preset == "command" {
                    changed |= field_row(ui, "Command", &mut s.cleanup.base_url, false, "mytool --system {system_file} < {prompt_file}");
                    changed |= field_row(ui, "Model", &mut s.cleanup.model, false, "optional, fills {model}");
                    ui.label(muted("The instructions and your words are also sent on standard input. {system_file} and {prompt_file} become files holding them. Whatever the command prints is pasted.").size(12.5));
                } else if crate::local_ai::is_local(&s.cleanup.preset) {
                    let preset = s.cleanup.preset.clone();
                    let name = crate::local_ai::server_name(&preset);
                    let state = self.models.lock().unwrap().get(&model_key(&s.cleanup, false)).cloned();
                    ui.horizontal_wrapped(|ui| match &state {
                        Some(ModelList::Ready(list)) if !list.entries.is_empty() => {
                            ui.label(RichText::new(format!("✔ {name} is running with {} model{}. Nothing you say leaves this PC.", list.entries.len(), if list.entries.len() == 1 { "" } else { "s" })).color(good()));
                        }
                        Some(ModelList::Ready(_)) => {
                            ui.label(RichText::new(format!("{name} is running but has no models yet. Download one below or in {name}.")).color(accent()));
                        }
                        Some(ModelList::Failed(e)) => {
                            ui.label(RichText::new(e).color(bad()));
                            if preset == "ollama" && crate::local_ai::ollama_installed() {
                                if ui.button("Start Ollama").clicked() {
                                    let (cache, c2, base) = (self.models.clone(), ctx.clone(), s.cleanup.base_url.clone());
                                    std::thread::spawn(move || {
                                        let _ = crate::local_ai::start_ollama(&crate::local_ai::ollama_api(&base));
                                        cache.lock().unwrap().clear();
                                        c2.request_repaint();
                                    });
                                }
                            } else if preset != "ollama" && ui.button(format!("Get {name}")).clicked() {
                                crate::local_ai::open_url(crate::local_ai::download_page(&preset));
                            }
                        }
                        _ => {
                            ui.spinner();
                            ui.label(muted(format!("Checking {name}…")).size(12.5));
                        }
                    });
                    changed |= model_picker(ui, "ai_models", &mut s.cleanup, false, &self.models, ctx, "blank = the best one it has");
                    if preset == "ollama" {
                        ollama_downloads(ui, ctx, &s.cleanup, &self.pull_status, &self.models, &self.local_found);
                    }
                    egui::CollapsingHeader::new(muted("Address (only if you changed the app's port)")).id_salt("local_address").show(ui, |ui| {
                        changed |= field_row(ui, "Address", &mut s.cleanup.base_url, false, "http://127.0.0.1:…/v1");
                        changed |= field_row(ui, "API key", &mut s.cleanup.api_key, true, "usually not needed");
                    });
                } else {
                    let known = CLEANUP_PRESETS.iter().find(|p| p.0 == s.cleanup.preset).map(|p| !p.2.is_empty()).unwrap_or(false);
                    if !known {
                        changed |= field_row(ui, "Address", &mut s.cleanup.base_url, false, "https://…/v1");
                    }
                    changed |= model_picker(ui, "ai_models", &mut s.cleanup, false, &self.models, ctx, "model name");
                    ui.horizontal(|ui| {
                        changed |= field_row(ui, "API key", &mut s.cleanup.api_key, !self.show_ai_key, "paste your key");
                        if ui.small_button(if self.show_ai_key { "Hide" } else { "Show" }).clicked() {
                            self.show_ai_key = !self.show_ai_key;
                        }
                        if let Some(page) = providers::key_page(&s.cleanup.preset) {
                            if ui.button("Get a key").on_hover_text(page).clicked() {
                                crate::local_ai::open_url(page);
                            }
                        }
                    });
                    if known {
                        egui::CollapsingHeader::new(muted("Address")).id_salt("cloud_address").show(ui, |ui| {
                            changed |= field_row(ui, "Address", &mut s.cleanup.base_url, false, "https://…/v1");
                        });
                    }
                    ui.label(muted("Your words go to this provider under your own account. The key is kept in this computer's password store.").size(12.5));
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    left_label(ui, 110.0, muted("Speed"));
                    for (id, label, _) in SPEEDS {
                        if ui.selectable_label(s.speed == *id, *label).clicked() {
                            s.speed = id.to_string();
                            changed = true;
                        }
                    }
                });
                let desc = SPEEDS.iter().find(|x| x.0 == s.speed).map(|x| x.2).unwrap_or("");
                ui.label(muted(desc).size(12.5));
                ui.horizontal_wrapped(|ui| {
                    left_label(ui, 110.0, muted("Thinking"));
                    for (id, label) in [("", "automatic"), ("low", "low"), ("medium", "medium"), ("high", "high")] {
                        if ui.selectable_label(s.reasoning == id, label).clicked() {
                            s.reasoning = id.into();
                            changed = true;
                        }
                    }
                    ui.label(muted("Automatic uses low effort on supported OpenAI models unless you choose Best quality.").size(12.5));
                });
                changed |= toggle_row(
                    ui,
                    "Skip the AI when there's nothing to fix",
                    "Short, already well-written sentences (at the Tidy or Correct level) are typed at once, without waiting for the AI.",
                    &mut s.skip_clean,
                );
                ui.horizontal_wrapped(|ui| {
                    left_label(ui, 110.0, muted("Longest wait"));
                    changed |= ui.add(egui::DragValue::new(&mut s.ai_wait_secs).range(0.0..=60.0).speed(0.25).suffix(" s")).changed();
                    let note = if s.ai_wait_secs > 0.0 {
                        "then QuietFlow's own tidy-up is typed instead".to_string()
                    } else if s.speed == "fast" {
                        format!("0 = no limit, except {:.0} s in Fastest", crate::store::FAST_AI_WAIT_SECS)
                    } else {
                        "0 = wait as long as the AI takes".to_string()
                    };
                    ui.label(muted(note).size(12.5));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Test with a sample").clicked() {
                        let (cfg, speed) = (s.cleanup.clone(), s.speed.clone());
                        let sys = crate::prompt::system(&s.level, crate::store::DEFAULT_TONE, &[], &[], "");
                        run_test(&self.ai_test, ctx, move || {
                            let t0 = Instant::now();
                            let said = "um so for the trip i need to pack first my passport second the charger no wait third some snacks";
                            providers::chat(&cfg, &sys, &crate::prompt::user(said), &speed).map(|t| format!("✔ {:.1}s\n{}", t0.elapsed().as_secs_f32(), crate::prompt::tidy(&t)))
                        });
                    }
                    if ui.button("Speed check").on_hover_text("Three short cleanups, timed (the first includes connecting)").clicked() {
                        let (cfg, speed, level) = (s.cleanup.clone(), s.speed.clone(), s.level.clone());
                        let local = crate::local_ai::is_local(&s.cleanup.preset);
                        let sys = crate::prompt::system_with(&crate::prompt::Style { level: &level, tone: crate::store::DEFAULT_TONE, compact: speed == "fast", ..Default::default() });
                        run_test(&self.ai_test, ctx, move || {
                            let mut times = vec![];
                            for said in ["um so i'll be there at five", "can you send me the the report by friday", "thanks for the help today it was great"] {
                                let t0 = Instant::now();
                                providers::chat(&cfg, &sys, &crate::prompt::user(said), &speed)?;
                                times.push(t0.elapsed().as_secs_f32());
                            }
                            let first = times[0];
                            let rest = times[1..].iter().sum::<f32>() / (times.len() - 1) as f32;
                            let advice = if rest < 1.5 {
                                "Fast enough for everyday use."
                            } else if local {
                                "Slow on this PC: a smaller model (e.g. Qwen3 0.6B or Llama 3.2 1B) answers sooner."
                            } else if speed == "quality" {
                                "Try Balanced or Fastest, or a smaller, quicker model."
                            } else {
                                "A smaller, quicker model (or Groq) answers sooner."
                            };
                            Ok(format!("✔ First answer {first:.1} s, then about {rest:.1} s each. {advice}"))
                        });
                    }
                });
                status_line(ui, &self.ai_test);
            }
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_testset(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        card(ui, |ui| {
            heading(ui, "Cleanup test set");
            ui.label(muted(
                "24 sentences in three groups. Changes of mind: “at 6, actually 7”. Only looks like one: “No, I actually \
                 think…” must stay as it is. Just that part: only the corrected item may change. Run it after changing the AI \
                 or its model to see how well it does. A critical error means the meaning changed.",
            ));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Run with QuietFlow's own tidy-up (no AI)").clicked() {
                    run_test(&self.misc, ctx, || {
                        let r = crate::cleanup::run_tests(&|s| crate::prompt::local_format(&crate::cleanup::prepass(s, &crate::cleanup::Opts::default()).text));
                        Ok(format!("✔ {}", crate::cleanup::score_line(&r)))
                    });
                }
                if dark_button(ui, "Run with my AI").clicked() {
                    let st = self.store.lock().unwrap().settings.clone();
                    run_test(&self.misc, ctx, move || {
                        let failures = std::sync::Mutex::new(Vec::new());
                        let r = crate::cleanup::run_tests(&|s| clean_one(&st, s));
                        for x in r.iter().filter(|x| !x.passed) {
                            failures.lock().unwrap().push(format!("✗ “{}” → “{}”", x.said, x.got));
                        }
                        let f = failures.into_inner().unwrap();
                        Ok(format!("✔ {}{}{}", crate::cleanup::score_line(&r), if f.is_empty() { "" } else { "\n" }, f.join("\n")))
                    });
                }
            });
            status_line(ui, &self.misc);
        });
    }

    // ------------------------------------------------------------ Code

    fn s_coding(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Code");
            changed |= toggle_row(ui, "Code names in editors and terminals", "In code editors, “user underscore id” becomes user_id and “main dot rs” becomes main.rs.", &mut s.code_names);
            changed |= toggle_row(ui, "Mention files by name in AI chat", "A file name you say is typed as a mention, such as @main.rs, in code editors whose AI chat understands mentions.", &mut s.file_mentions);
            changed |= toggle_row(ui, "Spoken code casing", "“camel case user name” → userName, “snake case max retries” → max_retries, also pascal, kebab and constant case.", &mut s.code_syntax);
            changed |= toggle_row(ui, "Spoken symbols", "“open paren”, “close bracket”, “at sign”, “double equals”, “arrow”… become the symbol. “Spelled K-A-R-L-A” types KARLA.", &mut s.spoken_symbols);
            changed |= toggle_row(ui, "Developer vocabulary", "GitHub, Kubernetes, PostgreSQL, TypeScript, OAuth and 70 more, written correctly.", &mut s.dev_vocab);
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    // ------------------------------------------------------------ Integrations

    fn s_mcp(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        card(ui, |ui| {
            heading(ui, "Connect your AI apps (MCP)");
            ui.label(muted(
                "Let Claude, ChatGPT/Codex, Cursor, OpenClaw and other AI apps read and search what you've dictated and your \
                 meeting notes, ask you something and hear your answer, read text aloud, transcribe files, add vocabulary words, \
                 saved phrases and notes, and clean up text with your chosen AI. Everything stays on this computer.",
            ));
            ui.add_space(4.0);
            let status = self.connect_status.lock().unwrap().clone();
            for (id, label, how) in crate::mcp::CLIENTS {
                ui.horizontal_wrapped(|ui| {
                    left_label(ui, 240.0, RichText::new(*label).color(ink()).strong());
                    if ui.button("Connect").on_hover_text(*how).clicked() {
                        let (slot, c2, id_s) = (self.connect_status.clone(), ctx.clone(), id.to_string());
                        slot.lock().unwrap().insert(id_s.clone(), (true, "Connecting…".into()));
                        std::thread::spawn(move || {
                            let r = crate::mcp::connect(&id_s);
                            slot.lock().unwrap().insert(
                                id_s,
                                match r {
                                    Ok(m) => (true, format!("✔ {m}")),
                                    Err(e) => (false, e),
                                },
                            );
                            c2.request_repaint();
                        });
                    }
                    if let Some((ok, msg)) = status.get(*id) {
                        ui.add(egui::Label::new(RichText::new(msg).color(if *ok { good() } else { bad() }).size(12.5)).wrap());
                    } else {
                        ui.label(muted(*how).size(12.5));
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                left_label(ui, 240.0, RichText::new("A program of your choice").color(ink()).strong());
                if ui.button("Copy settings").on_hover_text("Paste this into the program's MCP settings").clicked() {
                    ctx.copy_text(crate::mcp::config_json());
                    self.connect_status.lock().unwrap().insert("other".into(), (true, "✔ Copied. Paste it into the program's MCP settings.".into()));
                }
                if let Some((ok, msg)) = status.get("other") {
                    ui.label(RichText::new(msg).color(if *ok { good() } else { bad() }).size(12.5));
                } else {
                    ui.label(muted("runs  quietflow --mcp").size(12.5));
                }
            });
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            changed |= toggle_row(ui, "Let AI apps make changes", "Edit the text of past dictations and change chosen settings (cleanup level, tone, languages). Adding vocabulary words, saved phrases and notes is always allowed.", &mut store.settings.mcp_write);
        });
        if changed {
            self.mark();
        }
    }

    fn s_api(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Local API, webhooks and scripts");
            changed |= toggle_row(ui, "Local API on this computer", "For your own scripts and tools: status, start and stop, history, transcribe, clean up, live events. Only this computer can reach it, with the token below.", &mut s.api_on);
            if s.api_on {
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Address"));
                    ui.label(RichText::new(format!("http://127.0.0.1:{}", s.api_port)).monospace().color(ink()));
                    ui.label(muted("port"));
                    changed |= ui.add(egui::DragValue::new(&mut s.api_port).range(1024..=65535)).changed();
                    match crate::api::running() {
                        Some((p, _)) if p == s.api_port => {
                            ui.label(RichText::new("✔ running").color(good()).size(12.5));
                        }
                        _ => {
                            ui.label(muted("starting…").size(12.5));
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Token"));
                    ui.label(RichText::new(format!("{}…", s.api_token.chars().take(8).collect::<String>())).monospace().color(ink()));
                    if ui.small_button("Copy").clicked() {
                        ctx.copy_text(s.api_token.clone());
                    }
                    if ui.small_button("Make a new one").clicked() {
                        s.api_token = store::random_token();
                        changed = true;
                    }
                });
                egui::CollapsingHeader::new(muted("Examples")).id_salt("api_examples").show(ui, |ui| {
                    let t = "TOKEN";
                    let port = s.api_port;
                    for line in [
                        format!("curl -H \"Authorization: Bearer {t}\" http://127.0.0.1:{port}/status"),
                        format!("curl -X POST -H \"Authorization: Bearer {t}\" http://127.0.0.1:{port}/toggle"),
                        format!("curl -H \"Authorization: Bearer {t}\" \"http://127.0.0.1:{port}/history?limit=5\""),
                        format!("curl -N -H \"Authorization: Bearer {t}\" http://127.0.0.1:{port}/events"),
                        format!("curl -X POST -H \"Authorization: Bearer {t}\" --data-binary @talk.wav \"http://127.0.0.1:{port}/transcribe?format=srt\""),
                        "quietflow --toggle    quietflow --status --json    quietflow --record --seconds 20".to_string(),
                    ] {
                        ui.label(RichText::new(line).monospace().size(12.0).color(ink()));
                    }
                });
            }
            ui.separator();
            changed |= field_row(ui, "Webhook", &mut s.webhook_url, false, "https://… gets each dictation as JSON (optional)");
            changed |= field_row(ui, "Program", &mut s.hook_command, false, "a command that gets each dictation as JSON on its input (optional)");
            ui.label(muted("Both run after every dictation. In Tone → Rules, an app can send its dictations only there instead of typing them.").size(12.5));
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_server(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let lockdown = store.settings.lockdown;
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Share this computer's speech engine");
            ui.label(muted("Other computers running QuietFlow can use this one's Whisper (handy when this one is faster). They pair once with a code; what they send is encrypted with their own key. Use it on your home network or over Tailscale."));
            if lockdown {
                ui.label(RichText::new("Lockdown mode is on, so sharing is off.").color(bad()));
                return;
            }
            changed |= toggle_row(ui, "Share it on my network", "", &mut s.lan_server);
            if s.lan_server {
                let ip = crate::api::local_ip().map(|i| i.to_string()).unwrap_or_else(|| "this computer's address".into());
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Address for the other computer:"));
                    ui.label(RichText::new(format!("{ip}:{}", s.api_port)).monospace().strong().color(ink()));
                });
                ui.horizontal_wrapped(|ui| match crate::api::pairing_code() {
                    Some((code, left)) => {
                        ui.label(muted("Pairing code:"));
                        ui.label(RichText::new(code).monospace().size(20.0).strong().color(accent()));
                        ui.label(muted(format!("valid {}:{:02} more", left / 60, left % 60)).size(12.5));
                        ctx.request_repaint_after(std::time::Duration::from_secs(1));
                    }
                    None => {
                        if dark_button(ui, "Make a pairing code").clicked() {
                            if let Err(e) = crate::api::new_pairing_code() {
                                self.toast(crate::controller::ToastKind::Bad, e);
                            }
                        }
                    }
                });
                if s.paired.is_empty() {
                    ui.label(muted("No computers paired yet."));
                }
                let mut remove = None;
                for (i, d) in s.paired.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        let recent = store::now() - d.last_seen < 120;
                        dot(ui, if recent { good() } else { muted_c() });
                        ui.label(RichText::new(&d.name).strong().color(ink()));
                        let seen = chrono::DateTime::from_timestamp(d.last_seen, 0).map(|t| t.with_timezone(&chrono::Local).format("%-d %b %H:%M").to_string()).unwrap_or_default();
                        ui.label(muted(format!("last seen {seen} from {} · {} recordings", d.last_ip, d.requests)).size(12.5));
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    s.paired.remove(i);
                    changed = true;
                }
            }
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_assistant(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let st = &mut *store;
        card(ui, |ui| {
            heading(ui, "Assistant (Ask)");
            ui.label(muted("Hold the Ask shortcut and ask anything: selected text is used as context. It also sets reminders (“remind me to call Sam at 4”), keeps notes and lists (“add milk to my shopping list”), adds appointments, and remembers what you tell it to."));
            changed |= field_row(ui, "Its name", &mut st.settings.assistant_name, false, "Quill");
            ui.horizontal_wrapped(|ui| {
                left_label(ui, 110.0, muted("Answers"));
                for (id, label) in [("short", "short"), ("medium", "a paragraph"), ("long", "thorough")] {
                    if ui.selectable_label(st.settings.assistant_reply == id, label).clicked() {
                        st.settings.assistant_reply = id.into();
                        changed = true;
                    }
                }
            });
            changed |= toggle_row(ui, "Read answers and reminders aloud", "With this computer's voice.", &mut st.settings.speak_answers);
            ui.horizontal(|ui| {
                ui.label(muted("Remind me about appointments"));
                changed |= ui.add(egui::DragValue::new(&mut st.settings.remind_before_mins).range(0..=240).suffix(" min")).changed();
                ui.label(muted("before"));
            });
            changed |= toggle_row(ui, "Memory", "Only what you ask it to remember (“remember that my office is room 4”). You can see and delete it here.", &mut st.settings.assistant_memory_on);
            let mut remove = None;
            for (i, m) in st.memories.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("• {m}")).color(ink()));
                    if x_button(ui).on_hover_text("Forget this").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                st.memories.remove(i);
                changed = true;
            }
            ui.horizontal_wrapped(|ui| {
                left_label(ui, 110.0, muted("Web search"));
                for (id, label) in [("off", "off"), ("duckduckgo", "DuckDuckGo (no key)"), ("brave", "Brave (key)"), ("tavily", "Tavily (key)"), ("searxng", "SearXNG (your server)")] {
                    if ui.selectable_label(st.settings.web_search == id, label).clicked() {
                        st.settings.web_search = id.into();
                        changed = true;
                    }
                }
            });
            match st.settings.web_search.as_str() {
                "brave" | "tavily" => changed |= field_row(ui, "Search key", &mut st.settings.web_search_key, true, "your key"),
                "searxng" => changed |= field_row(ui, "Server", &mut st.settings.web_search_url, false, "https://your-searxng"),
                _ => {}
            }
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_meetings(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let s = &mut store.settings;
        card(ui, |ui| {
            heading(ui, "Meetings");
            ui.horizontal_wrapped(|ui| {
                left_label(ui, 110.0, muted("Notes"));
                for (id, label, _) in store::MEETING_TEMPLATES {
                    if ui.selectable_label(s.meeting_template == *id, *label).clicked() {
                        s.meeting_template = id.to_string();
                        changed = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                left_label(ui, 110.0, muted("Next steps as"));
                for (id, label) in [("bullets", "bullet points"), ("todos", "a to-do list"), ("owners", "action items with owners")] {
                    if ui.selectable_label(s.meeting_output == id, label).clicked() {
                        s.meeting_output = id.into();
                        changed = true;
                    }
                }
            });
            changed |= toggle_row(ui, "Record the computer's sound too", "What the others say, as its own track (Windows; Linux with PulseAudio/PipeWire). Without it only your microphone is recorded.", &mut s.meeting_system_audio);
            changed |= toggle_row(ui, "Pause dictation during a meeting", "The talk shortcut does nothing while a meeting is being recorded (Ask still works).", &mut s.meeting_block_dictation);
            changed |= toggle_row(ui, "Notice calls and offer to take notes", "Zoom, Teams, Google Meet, Webex and Slack huddles, from their window titles.", &mut s.call_detection);
            if s.speech.preset == "local_whisper" {
                ui.horizontal(|ui| {
                    ui.label(muted("Speech model for meetings"));
                    egui::ComboBox::from_id_salt("meeting_model").selected_text(if s.meeting_model.is_empty() { "same as dictation".to_string() } else { s.meeting_model.clone() }).show_ui(ui, |ui| {
                        if ui.selectable_label(s.meeting_model.is_empty(), "same as dictation").clicked() {
                            s.meeting_model.clear();
                            changed = true;
                        }
                        for m in crate::local_whisper::MODELS.iter().filter(|m| crate::local_whisper::model_installed(m.file)) {
                            if ui.selectable_label(s.meeting_model == m.file, m.label).clicked() {
                                s.meeting_model = m.file.to_string();
                                changed = true;
                            }
                        }
                    });
                });
            }
            if crate::system::policy().meetings_off {
                ui.label(RichText::new("Your organisation has turned meeting recording off on this computer.").color(bad()));
            }
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    // ------------------------------------------------------------ Privacy

    fn s_history(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut clear = false;
        let mut export: Option<&'static str> = None;
        {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let s = &mut store.settings;
            card(ui, |ui| {
                heading(ui, "History");
                ui.label(muted(format!("Saved at {}", short_path(&store::shown_data_path()))));
                // "Save nothing": one switch for no history and no recordings.
                let mut nothing = !s.save_history && !s.keep_audio;
                if toggle_row(ui, "Save nothing", "Nothing is kept in history: no dictations and no recordings.", &mut nothing) {
                    s.save_history = !nothing;
                    s.keep_audio = !nothing;
                    changed = true;
                }
                changed |= toggle_row(ui, "Keep a history of dictations", "Off = nothing you dictate is saved.", &mut s.save_history);
                changed |= toggle_row(ui, "Keep the recordings", "For playing back, Retry and transcribing again with another model.", &mut s.keep_audio);
                if s.keep_audio {
                    ui.horizontal(|ui| {
                        ui.label(muted("Keep recordings for"));
                        changed |= ui.add(egui::DragValue::new(&mut s.audio_days).range(0..=3650).suffix(" days")).changed();
                        ui.label(muted("and at most"));
                        changed |= ui.add(egui::DragValue::new(&mut s.audio_budget_mb).range(0..=100_000).suffix(" MB")).changed();
                        ui.label(muted("(0 = no limit)").size(12.5));
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(muted("Keep dictations for"));
                    changed |= ui.add(egui::DragValue::new(&mut s.retention_days).range(0..=3650).suffix(" days")).changed();
                    ui.label(muted("and at most"));
                    changed |= ui.add(egui::DragValue::new(&mut s.retention_count).range(0..=1_000_000)).changed();
                    ui.label(muted("(0 = forever / no limit)").size(12.5));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Export:"));
                    for (f, label) in [("md", "Markdown"), ("txt", "Text"), ("json", "JSON"), ("zip", "ZIP with recordings")] {
                        if ui.small_button(label).clicked() {
                            export = Some(f);
                        }
                    }
                    if ui.button("Clear history").clicked() {
                        clear = true;
                    }
                });
                if !self.misc.lock().unwrap().is_none() {
                    status_line(ui, &self.misc);
                }
            });
            if clear {
                store.history.clear();
                store.prune();
                changed = true;
            }
            if let Some(f) = export {
                let msg = export_history(&store, f);
                *self.misc.lock().unwrap() = Some(msg);
            }
            if changed {
                store.prune();
            }
        }
        if changed {
            self.mark();
        }
    }

    fn s_security(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let policy = crate::system::policy();
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let has_pw = store.password.is_some();
        card(ui, |ui| {
            heading(ui, "Security");
            let mut lock = store.settings.lockdown;
            let note = if policy.lockdown { "Set by your organisation." } else { "Only services on this computer (or a paired one): cloud speech and AI, web search and sharing are off." };
            if toggle_row(ui, "Lockdown mode", note, &mut lock) && !policy.lockdown {
                store.settings.lockdown = lock;
                changed = true;
            }
            changed |= toggle_row(ui, "Keep API keys in the system's password store", if crate::keystore::available() { "Windows Credential Manager, macOS Keychain or the Linux Secret Service; never in QuietFlow's file." } else { "Not available on this computer (install secret-tool), so keys stay in QuietFlow's file." }, &mut store.settings.use_keychain);
            changed |= toggle_row(ui, "Access log", "Which app or tool used QuietFlow's data and when, never what it read.", &mut store.settings.access_log);
            if crate::secure::available() {
                changed |= toggle_row(ui, "Encrypt my data on this computer", "History, notes and settings are encrypted for your Windows account.", &mut store.settings.encrypt_history);
                if store.settings.encrypt_history {
                    ui.horizontal_wrapped(|ui| {
                        if has_pw {
                            ui.label(RichText::new("✔ Also locked with a password").color(good()));
                            if ui.small_button("Remove the password").clicked() {
                                store.password = None;
                                changed = true;
                            }
                        } else {
                            ui.add(egui::TextEdit::singleline(&mut self.new_password).password(true).hint_text("Password (optional)").desired_width(200.0));
                            if ui.button("Lock with this password").clicked() && self.new_password.len() >= 4 {
                                store.password = Some(self.new_password.clone());
                                self.new_password.clear();
                                changed = true;
                            }
                        }
                    });
                    ui.label(muted("With a password QuietFlow asks for it when it starts, and AI apps can't read your history. If you forget it, the data can't be opened.").size(12.5));
                }
            }
        });
        drop(store);
        if changed {
            self.mark();
        }
    }

    fn s_logs(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            card(ui, |ui| {
                heading(ui, "Logs and problems");
                changed |= toggle_row(ui, "Debug mode", "Write more detail to the log (never your words).", &mut store.settings.debug_log);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Show the log").clicked() {
                        self.log_view = Some(crate::system::read_log(&crate::system::log_path(), 200));
                    }
                    if ui.button("Show the access log").clicked() {
                        self.log_view = Some(crate::system::read_log(&crate::system::logs_dir().join("access.log"), 200));
                    }
                    if ui.button("Open the logs folder").clicked() {
                        let _ = std::fs::create_dir_all(crate::system::logs_dir());
                        crate::system::reveal(&crate::system::logs_dir());
                    }
                    if dark_button(ui, "Report a problem").on_hover_text("Saves a zip on your Desktop with logs and settings (no keys, no history) to send to whoever helps you").clicked() {
                        *self.misc.lock().unwrap() = Some(match crate::system::report_problem() {
                            Ok(p) => (true, format!("✔ Saved {}", short_path(&p))),
                            Err(e) => (false, e),
                        });
                    }
                });
                if let Some(text) = &self.log_view {
                    egui::ScrollArea::vertical().max_height(220.0).id_salt("log_scroll").show(ui, |ui| {
                        ui.label(RichText::new(if text.is_empty() { "(empty)" } else { text }).monospace().size(11.5).color(ink()));
                    });
                }
            });
        }
        if changed {
            self.mark();
        }
    }

    fn s_updates(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        let (repo, channel) = {
            let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let s = &mut store.settings;
            card(ui, |ui| {
                heading(ui, "Updates");
                ui.label(muted(format!("This is QuietFlow {}. Updates come from your own GitHub releases; each download is checked against the release's checksums before it is installed.", env!("CARGO_PKG_VERSION"))));
                changed |= field_row(ui, "Repository", &mut s.update_repo, false, "owner/quietflow");
                ui.horizontal_wrapped(|ui| {
                    left_label(ui, 110.0, muted("Channel"));
                    for (id, label) in [("stable", "stable"), ("beta", "beta (pre-releases too)")] {
                        if ui.selectable_label(s.update_channel == id, label).clicked() {
                            s.update_channel = id.into();
                            changed = true;
                        }
                    }
                });
            });
            (s.update_repo.clone(), s.update_channel.clone())
        };
        ui.horizontal_wrapped(|ui| {
            if ui.button("Check for updates").clicked() && !repo.trim().is_empty() {
                let (slot, upd, c2) = (self.misc.clone(), self.update.clone(), ctx.clone());
                *slot.lock().unwrap() = Some((true, "Checking…".into()));
                std::thread::spawn(move || {
                    *slot.lock().unwrap() = Some(match crate::system::check_update(&repo, &channel) {
                        Ok(Some(u)) => {
                            let m = format!("✔ QuietFlow {} is available", u.version);
                            *upd.lock().unwrap() = Some(u);
                            (true, m)
                        }
                        Ok(None) => (true, "✔ You have the newest version.".into()),
                        Err(e) => (false, e),
                    });
                    c2.request_repaint();
                });
            }
            let update = self.update.lock().unwrap().clone();
            if let Some(u) = update {
                if ui.button("What's new").on_hover_text(&u.page).clicked() {
                    crate::local_ai::open_url(&u.page);
                }
                if dark_button(ui, &format!("Install {}", u.version)).on_hover_text(u.notes.chars().take(600).collect::<String>()).clicked() {
                    let (slot, c2) = (self.misc.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let s2 = slot.clone();
                        let r = crate::system::install_update(&u, &move |m| *s2.lock().unwrap() = Some((true, format!("{m}…"))));
                        *slot.lock().unwrap() = Some(match r {
                            Ok(m) => (true, m),
                            Err(e) => (false, e),
                        });
                        c2.request_repaint();
                    });
                }
            }
        });
        status_line(ui, &self.misc);
        if changed {
            self.mark();
        }
    }
}

/// A label in a fixed-width column, left-aligned (cut with "…" when too long).
fn left_label(ui: &mut egui::Ui, width: f32, text: RichText) {
    ui.allocate_ui_with_layout(egui::Vec2::new(width, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}

fn audio_default() -> String {
    let n = crate::audio::default_input_name();
    if n.is_empty() {
        "none found".into()
    } else {
        n
    }
}

/// The whole cleanup pipeline on one sentence (for the test set).
pub fn clean_one(st: &store::Settings, said: &str) -> String {
    let o = crate::cleanup::Opts::default();
    let prep = crate::cleanup::prepass(said, &o);
    if st.cleanup.preset == "off" || st.level == "verbatim" {
        return crate::prompt::local_format(&prep.text);
    }
    let sys = crate::prompt::system(&st.level, crate::store::DEFAULT_TONE, &[], &[], "");
    match providers::chat(&st.cleanup, &sys, &crate::prompt::user(&prep.text), "balanced") {
        Ok(a) => {
            let a = crate::prompt::tidy(&a);
            if crate::cleanup::guard(&prep.text, &a, &st.level, &[]).is_err() || crate::prompt::looks_broken(&prep.text, &a) {
                crate::prompt::local_format(&prep.text)
            } else {
                a
            }
        }
        Err(e) => format!("(error: {e})"),
    }
}

/// History to a file on the Desktop: Markdown, text, JSON, or a ZIP with the recordings.
fn export_history(s: &Store, format: &str) -> (bool, String) {
    use std::io::Write;
    let dir = dirs::desktop_dir().or_else(dirs::home_dir).unwrap_or_default();
    let stamp = chrono::Local::now().format("%Y-%m-%d");
    let when = |ts: i64| chrono::DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
    let items: Vec<&store::Entry> = s.history.iter().filter(|e| !e.dismissed && !e.failed).collect();
    let json = serde_json::to_string_pretty(&items.iter().map(|e| serde_json::json!({"time": when(e.ts), "app": e.app, "text": e.text, "said": e.raw, "words": e.words, "mode": e.mode, "audio": e.audio})).collect::<Vec<_>>()).unwrap_or_default();
    let result = match format {
        "json" => {
            let p = dir.join(format!("QuietFlow-history-{stamp}.json"));
            std::fs::write(&p, json).map(|_| p)
        }
        "txt" => {
            let p = dir.join(format!("QuietFlow-history-{stamp}.txt"));
            let t: String = items.iter().map(|e| format!("[{}] {}\n{}\n\n", when(e.ts), e.app, e.text)).collect();
            std::fs::write(&p, t).map(|_| p)
        }
        "zip" => {
            let p = dir.join(format!("QuietFlow-history-{stamp}.zip"));
            (|| -> std::io::Result<std::path::PathBuf> {
                let f = std::fs::File::create(&p)?;
                let mut z = zip::ZipWriter::new(f);
                let opts = zip::write::SimpleFileOptions::default();
                z.start_file("history.json", opts)?;
                z.write_all(json.as_bytes())?;
                for e in items.iter().filter(|e| !e.audio.is_empty()) {
                    if let Ok(b) = std::fs::read(store::audio_dir().join(&e.audio)) {
                        z.start_file(format!("recordings/{}", e.audio), opts)?;
                        z.write_all(&b)?;
                    }
                }
                z.finish()?;
                Ok(p.clone())
            })()
        }
        _ => {
            let p = dir.join(format!("QuietFlow-history-{stamp}.md"));
            let mut t = String::from("# QuietFlow history\n\n");
            for e in &items {
                t.push_str(&format!("**{}** · {}\n\n{}\n\n", when(e.ts), e.app, e.text));
            }
            std::fs::write(&p, t).map(|_| p)
        }
    };
    match result {
        Ok(p) => (true, format!("✔ Saved {}", short_path(&p))),
        Err(e) => (false, e.to_string()),
    }
}
