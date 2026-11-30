//! The floating bar (bottom or top of the screen, three sizes).
//! Idle: a small handle that grows when hovered and starts hands-free dictation when clicked.
//! Recording: cancel button, live waveform (or live words), timer, stop button; a colour per mode
//! (dictate, Voice edit, Ask, Notepad), a muted sign while Space is held, and a warning
//! before the longest recording. Then the stage, then the result with Undo / Retry / "Use what I
//! said" when they apply. The native window is clipped to the pill shape and never takes focus.

use crate::controller::{BarAction, Cmd, Phase};
use crate::hotkey::Hold;
use crate::winapi;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Rounding, Sense, Stroke, Vec2};
use std::collections::VecDeque;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub const BAR_TITLE: &str = "QuietFlow bar";
const WIN: Vec2 = Vec2::new(380.0, 70.0);
/// Gap between the bar and the edge of the screen, in points.
const EDGE_GAP: f32 = 56.0;
const PILL: Color32 = Color32::from_rgb(0x17, 0x16, 0x15);
const EDGE: Color32 = Color32::from_rgb(0x3A, 0x38, 0x35);
const RED: Color32 = Color32::from_rgb(0xF0, 0x4E, 0x43);
const GREEN: Color32 = Color32::from_rgb(0x8F, 0xE3, 0xB0);
const PINK: Color32 = Color32::from_rgb(0xFF, 0xA8, 0x9E);
const SOFT: Color32 = Color32::from_gray(170);
const LEVELS: usize = 42;

/// Each mode has its own accent, so it's clear what the recording is for.
fn mode_colour(m: Hold) -> Color32 {
    match m {
        Hold::Dictate | Hold::Cleanup => RED,
        Hold::Command => Color32::from_rgb(0xA6, 0x8B, 0xFA),
        Hold::Ask => Color32::from_rgb(0x5B, 0xB8, 0xF0),
        Hold::Scratch => Color32::from_rgb(0xF2, 0xC1, 0x4E),
    }
}

fn mode_name(m: Hold) -> &'static str {
    match m {
        Hold::Dictate => "",
        Hold::Cleanup => "with cleanup",
        Hold::Command => "voice edit",
        Hold::Ask => "ask",
        Hold::Scratch => "notepad",
    }
}

pub struct Bar {
    levels: VecDeque<f32>,
    smooth: f32,
    hovered: bool,
    left_at: Option<Instant>,
    hwnd: isize,
    shaped: Option<(isize, [i32; 4])>,
    visible: bool,
}

impl Default for Bar {
    fn default() -> Self {
        Self { levels: VecDeque::from(vec![0.0; LEVELS]), smooth: 0.0, hovered: false, left_at: None, hwnd: 0, shaped: None, visible: false }
    }
}

pub struct BarInput<'a> {
    pub phase: &'a Phase,
    pub stage: &'a str,
    pub tx: &'a Sender<Cmd>,
    pub idle_visible: bool,
    pub combo: &'a str,
    pub muted: bool,
    pub preview: &'a str,
    pub warn: Option<&'a str>,
    pub top: bool,
    pub scale: f32,
}

impl<'a> BarInput<'a> {
    /// For still pictures of the bar.
    pub fn preview(phase: &'a Phase, stage: &'a str, tx: &'a Sender<Cmd>, combo: &'a str) -> Self {
        BarInput { phase, stage, tx, idle_visible: true, combo, muted: false, preview: "", warn: None, top: false, scale: 1.0 }
    }
}

impl Bar {
    /// Feed the microphone level (called every frame of the main window).
    pub fn push_level(&mut self, level: f32, recording: bool) {
        if !recording {
            self.smooth = 0.0;
            return;
        }
        // Quick rise, slower fall, so speech looks lively but not jittery.
        let target = level.sqrt();
        self.smooth = if target > self.smooth { target } else { self.smooth * 0.82 + target * 0.18 };
        self.levels.pop_front();
        self.levels.push_back(self.smooth);
    }

    pub fn show(&mut self, ctx: &egui::Context, inp: BarInput) {
        let idle = matches!(inp.phase, Phase::Idle);
        if idle && !inp.idle_visible {
            // Not drawing the viewport closes its window; forget the old handle.
            self.visible = false;
            self.hwnd = 0;
            self.shaped = None;
            return;
        }
        if !self.visible {
            self.visible = true;
            self.hwnd = 0;
            self.shaped = None;
        }
        let win = WIN * inp.scale;
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1920.0, 1080.0));
        let y = if inp.top { EDGE_GAP * 0.4 } else { monitor.y - win.y - EDGE_GAP };
        let pos = egui::pos2((monitor.x - win.x) / 2.0, y);
        let builder = egui::ViewportBuilder::default()
            .with_title(BAR_TITLE)
            .with_inner_size(win)
            .with_position(pos)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_mouse_passthrough(false);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("quietflow_bar"), builder, |vctx, _class| {
            self.draw(vctx, &inp);
        });
    }

    fn draw(&mut self, ctx: &egui::Context, inp: &BarInput) {
        let full = ctx.screen_rect();
        let ppp = ctx.pixels_per_point();
        let now = Instant::now();

        // Hover with a short grace period so the bar doesn't flicker at its edge.
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let target = self.target_size(inp) * inp.scale.clamp(0.7, 1.3);
        let w = ctx.animate_value_with_time(egui::Id::new("qf_bar_w"), target.x, 0.16);
        let h = ctx.animate_value_with_time(egui::Id::new("qf_bar_h"), target.y, 0.16);
        let cy = if inp.top { full.top() + 8.0 + h / 2.0 } else { full.bottom() - 8.0 - h / 2.0 };
        let rect = Rect::from_center_size(egui::pos2(full.center().x, cy), Vec2::new(w, h));
        let inside = pointer.map(|p| rect.expand(6.0).contains(p)).unwrap_or(false);
        if inside {
            self.hovered = true;
            self.left_at = None;
        } else if self.hovered {
            let t = *self.left_at.get_or_insert(now);
            if now.duration_since(t) > Duration::from_millis(350) {
                self.hovered = false;
                self.left_at = None;
            }
        }

        // Clip the native window to the pill (fixes the dark box around it).
        if self.hwnd == 0 {
            self.hwnd = winapi::find_window(BAR_TITLE);
        }
        let px = [(rect.left() * ppp).floor() as i32, (rect.top() * ppp).floor() as i32, (rect.right() * ppp).ceil() as i32, (rect.bottom() * ppp).ceil() as i32];
        if self.hwnd != 0 && self.shaped != Some((self.hwnd, px)) {
            winapi::shape_window(self.hwnd, px[0], px[1], px[2], px[3], (h * ppp).round() as i32);
            self.shaped = Some((self.hwnd, px));
        }

        egui::CentralPanel::default().frame(egui::Frame::none().fill(Color32::TRANSPARENT)).show(ctx, |ui| self.paint(ui, rect, w, h, inp));
        let busy = !matches!(inp.phase, Phase::Idle);
        let animating = (w - target.x).abs() > 0.5 || (h - target.y).abs() > 0.5;
        if busy || animating {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.hovered {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// A still picture of the bar in a given state, drawn inside the main window (Settings preview).
    pub fn preview(ui: &mut egui::Ui, inp: &BarInput, hovered: bool) {
        let mut b = Bar { hovered, ..Bar::default() };
        for (i, l) in b.levels.iter_mut().enumerate() {
            *l = ((i as f32 * 0.55).sin().abs() * 0.55 + 0.08) * (0.4 + 0.6 * i as f32 / LEVELS as f32);
        }
        let size = b.target_size(inp);
        let (area, _) = ui.allocate_exact_size(Vec2::new(WIN.x, 56.0), Sense::hover());
        ui.painter().rect_filled(area, Rounding::same(10.0), Color32::from_rgb(0x3B, 0x4A, 0x5C));
        let rect = Rect::from_center_size(area.center(), size);
        let n = ui.next_auto_id();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt(n));
        b.paint(&mut child, rect, size.x, size.y, inp);
    }

    fn action_button(ui: &mut egui::Ui, p: &egui::Painter, rect: Rect, label: &str, id: &str) -> bool {
        let font = FontId::proportional(12.0);
        let galley = p.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
        let size = galley.size() + Vec2::new(18.0, 8.0);
        let r = Rect::from_center_size(rect.right_center() - Vec2::new(size.x / 2.0 + 10.0, 0.0), size);
        let resp = ui.interact(r, ui.id().with(id), Sense::click());
        p.rect_filled(r, Rounding::same(size.y / 2.0), if resp.hovered() { Color32::from_gray(80) } else { Color32::from_gray(55) });
        p.text(r.center(), Align2::CENTER_CENTER, label, font, Color32::WHITE);
        resp.clicked()
    }

    fn paint(&mut self, ui: &mut egui::Ui, rect: Rect, w: f32, h: f32, inp: &BarInput) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        // Drawn a little larger than the clip so its edge is solid colour.
        p.rect_filled(rect.expand(2.0), Rounding::same(h / 2.0 + 2.0), PILL);
        p.rect_stroke(rect.shrink(0.75), Rounding::same(h / 2.0), Stroke::new(1.0_f32, EDGE));
        let t = ui.input(|i| i.time) as f32;
        let font = FontId::proportional(13.5);
        let small = FontId::proportional(12.0);

        match inp.phase {
            Phase::Idle => {
                let resp = ui.interact(rect, ui.id().with("qf_bar_idle"), Sense::click());
                if w < 120.0 {
                    // Collapsed handle: a few quiet bars.
                    for i in 0..5 {
                        let x = rect.center().x - 10.0 + i as f32 * 5.0;
                        let bh = [3.0_f32, 5.0, 7.0, 5.0, 3.0][i].min((h - 4.0).max(1.0));
                        p.line_segment([egui::pos2(x, rect.center().y - bh / 2.0), egui::pos2(x, rect.center().y + bh / 2.0)], Stroke::new(2.0_f32, Color32::from_gray(120)));
                    }
                } else {
                    let mic = rect.left_center() + Vec2::new(22.0, 0.0);
                    p.circle_filled(mic, 12.0, if resp.hovered() { RED } else { Color32::from_gray(55) });
                    mic_icon(&p, mic, Color32::WHITE);
                    if w > 200.0 {
                        p.text(rect.left_center() + Vec2::new(44.0, 0.0), Align2::LEFT_CENTER, format!("Click to dictate  ·  or hold {}", inp.combo), small.clone(), SOFT);
                    }
                }
                if resp.clicked() {
                    let _ = inp.tx.send(Cmd::UiStart);
                }
            }
            Phase::Recording { since, locked, mode } => {
                let accent = mode_colour(*mode);
                // Cancel button.
                let cancel_c = rect.left_center() + Vec2::new(24.0, 0.0);
                let cancel = ui.interact(Rect::from_center_size(cancel_c, Vec2::splat(28.0)), ui.id().with("qf_cancel"), Sense::click());
                p.circle_filled(cancel_c, 13.0, if cancel.hovered() { Color32::from_gray(80) } else { Color32::from_gray(52) });
                let d = 4.5;
                for (a, b) in [(Vec2::new(-d, -d), Vec2::new(d, d)), (Vec2::new(-d, d), Vec2::new(d, -d))] {
                    p.line_segment([cancel_c + a, cancel_c + b], Stroke::new(1.8_f32, Color32::WHITE));
                }
                if cancel.on_hover_text("Cancel (Esc) — you can undo it for a few seconds").clicked() {
                    let _ = inp.tx.send(Cmd::UiCancel);
                }
                // Stop button.
                let stop_c = rect.right_center() - Vec2::new(24.0, 0.0);
                let stop = ui.interact(Rect::from_center_size(stop_c, Vec2::splat(28.0)), ui.id().with("qf_stop"), Sense::click());
                let pulse = 0.75 + 0.25 * (t * 3.5).sin().abs();
                p.circle_filled(stop_c, 13.0, if stop.hovered() { accent } else { accent.gamma_multiply(pulse) });
                p.rect_filled(Rect::from_center_size(stop_c, Vec2::splat(8.0)), Rounding::same(1.5), Color32::WHITE);
                if stop.on_hover_text("Finish").clicked() {
                    let _ = inp.tx.send(Cmd::UiStop);
                }
                // Timer, with what kind of recording this is under it.
                let secs = since.elapsed().as_secs();
                let timer = format!("{}:{:02}", secs / 60, secs % 60);
                let timer_x = stop_c.x - 22.0;
                let sub = if let Some(w) = inp.warn {
                    w.to_string()
                } else if inp.muted {
                    "muted".to_string()
                } else if *locked {
                    if mode_name(*mode).is_empty() { "hands-free".to_string() } else { mode_name(*mode).to_string() }
                } else {
                    mode_name(*mode).to_string()
                };
                let ty = if sub.is_empty() { rect.center().y } else { rect.center().y - 6.0 };
                p.text(egui::pos2(timer_x, ty), Align2::RIGHT_CENTER, &timer, small.clone(), SOFT);
                if !sub.is_empty() {
                    let col = if inp.warn.is_some() { PINK } else if inp.muted { Color32::from_rgb(0xF2, 0xC1, 0x4E) } else { accent.gamma_multiply(0.9) };
                    p.text(egui::pos2(timer_x, rect.center().y + 8.0), Align2::RIGHT_CENTER, sub, FontId::proportional(9.5), col);
                }
                let left = cancel_c.x + 22.0;
                let right = timer_x - 62.0;
                if !inp.preview.is_empty() {
                    // Live words instead of the waveform.
                    let clip = Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(right + 8.0, rect.bottom()));
                    p.with_clip_rect(clip).text(egui::pos2(right + 8.0, rect.center().y), Align2::RIGHT_CENTER, inp.preview, small.clone(), Color32::WHITE);
                } else {
                    // Waveform, mirrored around the middle; older bars fade. Flat while muted.
                    let n = self.levels.len().max(1);
                    let step = (right - left) / n as f32;
                    for (i, l) in self.levels.iter().enumerate() {
                        let x = left + step * (i as f32 + 0.5);
                        // While the bar is still growing from its small idle size, h - 16 can be below 2;
                        // clamp() panics when its lower bound is above its upper bound (this was the crash).
                        let level = if inp.muted { 0.0 } else { *l };
                        let bh = (level * 70.0).max(2.0).min((h - 16.0).max(2.0));
                        let a = 0.35 + 0.65 * (i as f32 / n as f32);
                        p.line_segment(
                            [egui::pos2(x, rect.center().y - bh / 2.0), egui::pos2(x, rect.center().y + bh / 2.0)],
                            Stroke::new((step * 0.55).clamp(1.5, 3.0), Color32::WHITE.gamma_multiply(a)),
                        );
                    }
                }
            }
            Phase::Processing { since, mode } => {
                // A light sweep across the bar plus the current stage.
                let accent = mode_colour(*mode);
                let sweep = (t * 0.9).fract();
                let sx = rect.left() + rect.width() * sweep;
                for k in 0..14 {
                    let x = sx - k as f32 * 6.0;
                    if x > rect.left() + 10.0 && x < rect.right() - 10.0 {
                        p.line_segment([egui::pos2(x, rect.bottom() - 4.0), egui::pos2(x + 5.0, rect.bottom() - 4.0)], Stroke::new(2.0_f32, accent.gamma_multiply(0.6 * (1.0 - k as f32 / 14.0))));
                    }
                }
                for i in 0..3 {
                    let a = 0.3 + 0.7 * ((t * 5.0 - i as f32 * 0.6).sin() * 0.5 + 0.5);
                    p.circle_filled(rect.left_center() + Vec2::new(24.0 + i as f32 * 11.0, 0.0), 3.5, Color32::WHITE.gamma_multiply(a));
                }
                let stage = if inp.stage.is_empty() { "Working…" } else { inp.stage };
                p.text(rect.left_center() + Vec2::new(64.0, 0.0), Align2::LEFT_CENTER, stage, font.clone(), Color32::WHITE);
                p.text(rect.right_center() - Vec2::new(18.0, 0.0), Align2::RIGHT_CENTER, format!("{:.1}s", since.elapsed().as_secs_f32()), small.clone(), SOFT);
            }
            Phase::Done { msg, action, .. } => {
                let c = rect.left_center() + Vec2::new(22.0, 0.0);
                p.circle_filled(c, 11.0, GREEN.gamma_multiply(0.25));
                p.line_segment([c + Vec2::new(-5.0, 0.0), c + Vec2::new(-1.5, 3.5)], Stroke::new(2.0_f32, GREEN));
                p.line_segment([c + Vec2::new(-1.5, 3.5), c + Vec2::new(5.0, -4.0)], Stroke::new(2.0_f32, GREEN));
                p.text(rect.left_center() + Vec2::new(42.0, 0.0), Align2::LEFT_CENTER, msg, font.clone(), Color32::WHITE);
                let label = match action {
                    BarAction::UndoCancel => Some("Undo"),
                    BarAction::UseOriginal => Some("Use what I said"),
                    BarAction::Retry(_) => Some("Retry"),
                    _ => None,
                };
                if let Some(l) = label {
                    if Self::action_button(ui, &p, rect, l, "qf_done_action") {
                        let _ = inp.tx.send(Cmd::UiAction(action.clone()));
                    }
                }
            }
            Phase::Failed { msg, action, .. } => {
                let c = rect.left_center() + Vec2::new(22.0, 0.0);
                p.circle_filled(c, 11.0, PINK.gamma_multiply(0.25));
                p.text(c, Align2::CENTER_CENTER, "!", FontId::proportional(14.0), PINK);
                p.text(rect.left_center() + Vec2::new(42.0, 0.0), Align2::LEFT_CENTER, msg, small.clone(), PINK);
                if let BarAction::Retry(_) = action {
                    if Self::action_button(ui, &p, rect, "Retry", "qf_fail_retry") {
                        let _ = inp.tx.send(Cmd::UiAction(action.clone()));
                    }
                } else {
                    let resp = ui.interact(rect, ui.id().with("qf_bar_failed"), Sense::click());
                    if resp.on_hover_text("Open QuietFlow to see what happened").clicked() {
                        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                    }
                }
            }
        }
    }

    fn target_size(&self, inp: &BarInput) -> Vec2 {
        match inp.phase {
            Phase::Idle if self.hovered => Vec2::new(264.0, 40.0),
            Phase::Idle => Vec2::new(64.0, 12.0),
            Phase::Recording { .. } if !inp.preview.is_empty() => Vec2::new(360.0, 46.0),
            Phase::Recording { .. } => Vec2::new(300.0, 46.0),
            Phase::Processing { .. } => Vec2::new(230.0, 42.0),
            Phase::Done { msg, action, .. } | Phase::Failed { msg, action, .. } => {
                let extra = match action {
                    BarAction::UseOriginal => 120.0,
                    BarAction::UndoCancel | BarAction::Retry(_) => 64.0,
                    _ => 0.0,
                };
                Vec2::new((70.0 + msg.chars().count() as f32 * 7.2 + extra).clamp(150.0, WIN.x - 8.0), 42.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draw every state at every size the bar passes through while it animates (the hotkey crash
    /// happened when recording started while the bar was still small).
    #[test]
    fn draws_every_state_at_every_size() {
        let (tx, _rx) = std::sync::mpsc::channel::<Cmd>();
        let now = Instant::now();
        let phases = [
            Phase::Idle,
            Phase::Recording { since: now, locked: false, mode: Hold::Dictate },
            Phase::Recording { since: now, locked: true, mode: Hold::Command },
            Phase::Recording { since: now, locked: true, mode: Hold::Ask },
            Phase::Processing { since: now, mode: Hold::Dictate },
            Phase::Done { at: now, msg: "Pasted 3 words · 1.0s".into(), action: BarAction::UseOriginal },
            Phase::Done { at: now, msg: "Cancelled".into(), action: BarAction::UndoCancel },
            Phase::Failed { at: now, msg: "Something went wrong".into(), action: BarAction::Retry(1) },
        ];
        let ctx = egui::Context::default();
        for phase in &phases {
            for preview in ["", "and then we should"] {
                for (w, h) in [(1.0, 1.0), (64.0, 12.0), (80.0, 14.0), (150.0, 30.0), (300.0, 46.0)] {
                    let mut bar = Bar::default();
                    for l in bar.levels.iter_mut() {
                        *l = 0.9;
                    }
                    let mut inp = BarInput::preview(phase, "Tidying…", &tx, "Win + Shift");
                    inp.preview = preview;
                    inp.muted = preview.is_empty();
                    inp.warn = Some("30 s left");
                    let _ = ctx.run(egui::RawInput::default(), |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let rect = Rect::from_center_size(egui::pos2(170.0, 30.0), Vec2::new(w, h));
                            bar.paint(ui, rect, w, h, &inp);
                        });
                    });
                }
            }
        }
    }
}

fn mic_icon(p: &egui::Painter, c: egui::Pos2, col: Color32) {
    let body = Rect::from_center_size(c - Vec2::new(0.0, 2.0), Vec2::new(6.0, 10.0));
    p.rect_filled(body, Rounding::same(3.0), col);
    p.line_segment([c + Vec2::new(0.0, 4.0), c + Vec2::new(0.0, 7.0)], Stroke::new(1.5_f32, col));
    p.line_segment([c + Vec2::new(-3.0, 7.0), c + Vec2::new(3.0, 7.0)], Stroke::new(1.5_f32, col));
}
