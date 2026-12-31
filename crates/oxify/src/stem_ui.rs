//! 1:1 interactive 3D-projected Oxify Stem hardware replica.

use super::*;
use oxify_player::stem::{StemFx, StemKind};
use oxify_core::stem_model::{self, StemModelKind};

/// Projects a 3D point `(x, y, z)` on the puck into 2D screen space with subtle perspective.
fn project_3d(p: [f32; 3], tilt: Vec2, center: Vec2, radius: f32) -> (Vec2, f32) {
    let (cy, sy) = (tilt.x.cos(), tilt.x.sin());
    let (cx, sx) = (tilt.y.cos(), tilt.y.sin());
    // Yaw around Y, then pitch around X.
    let x1 = p[0] * cy + p[2] * sy;
    let z1 = -p[0] * sy + p[2] * cy;
    let y2 = p[1] * cx - z1 * sx;
    let z2 = p[1] * sx + z1 * cx;
    let persp = 1.0 / (1.0 - z2 * 0.28).max(0.45);
    (
        vec2(center.x + x1 * radius * persp, center.y + y2 * radius * persp),
        persp,
    )
}

impl Desk {
    /// Renders the 1:1 Oxify Stem modal when `self.v.stem_open` is true.
    pub(crate) fn stem_modal(&mut self, ctx: &mut Context) {
        if !self.v.stem_open {
            return;
        }
        let before_stem = self.v.stem.clone();
        let s = ctx.screen;
        let id = Id::new("oxify-stem-modal");
        let layer = ctx.layer(id, Order::Modal);

        // Dimmed backdrop; clicking outside closes the modal.
        let bg = ctx.interact(id.with("backdrop"), s, s, layer, Sense::Click);
        ctx.painter(layer, s).fill(s, 0., Color::BLACK.alpha(0.68));

        let card_w = (s.width() - 48.).clamp(420., 640.);
        let card_h = (s.height() - 48.).clamp(480., 680.);
        let card = Rect::from_center_size(s.center(), vec2(card_w, card_h));
        let mut ui = Ui::new(ctx, layer, id, card);
        ui.painter().fill(card, 22., Color::hex(0x161618).alpha(0.96));
        ui.painter().stroke(card, 22., 1., Color::white(0.14));

        // Header bar.
        let head = rect(card.left() + 20., card.top() + 14., card.width() - 40., 36.);
        text(&mut ui, head, "Oxify Stem", 18., Weight::Bold, WHITE);
        let close_r = rect(head.right() - 32., head.top() + 2., 32., 32.);
        let outside = bg.clicked() && ui.ctx.input.pointer.is_some_and(|p| !card.contains(p));
        if icon(&mut ui, "stem-close", close_r, Icon::Close, tr("Close"), false) || outside {
            self.v.stem_open = false;
            return;
        }

        // Now-playing + model status subtitle.
        let sub_r = rect(head.left(), head.bottom() + 2., head.width(), 20.);
        let track_label = self
            .audio
            .now_playing
            .as_ref()
            .map(|t| format!("{} — {}", t.title, t.artist_names))
            .unwrap_or_else(|| tr("No track playing").to_string());
        let model_kind = StemModelKind::from_index(self.extra.stem_model);
        let data_dir = stem_model::default_data_dir();
        let any_model = stem_model::any_installed(&data_dir);
        if !any_model {
            let banner = rect(head.left(), sub_r.bottom() + 6., head.width(), 24.);
            ui.painter().fill(banner, 6., Color::hex(0xffb84d).alpha(0.16));
            text(
                &mut ui,
                rect(banner.left() + 10., banner.top() + 3., banner.width() - 20., 18.),
                "Tip: Download a neural model in Settings → Oxify Stem for full AI stem separation.",
                11.5,
                Weight::Medium,
                Color::hex(0xffb84d),
            );
        }
        let sep = oxify_core::stem_infer::separation_status();
        let sep_active = sep.active.load(std::sync::atomic::Ordering::Relaxed);
        if sep_active {
            ui.ctx.request_repaint();
        }
        let sep_pct = sep.progress_pct.load(std::sync::atomic::Ordering::Relaxed);
        let sep_ready = self
            .audio
            .now_playing
            .as_ref()
            .is_some_and(|t| sep.ready_uri.lock().unwrap().as_deref() == Some(t.uri.as_str()));
        let model_badge = if sep_active {
            format!("Separating AI stems… {sep_pct}%")
        } else if sep_ready {
            format!("{} · AI Stems Active", model_kind.label())
        } else if stem_model::is_installed(&data_dir, model_kind) {
            model_kind.label().to_string()
        } else {
            "Real-time 4-band (download HTDemucs in Settings)".to_string()
        };
        text(&mut ui, sub_r, &format!("{track_label}  ·  {model_badge}"), 12., Weight::Regular, muted_color());

        // 3D Puck stage.
        let stage = rect(
            card.left() + 20.,
            sub_r.bottom() + 12.,
            card.width() - 40.,
            card.height() - 164.,
        );
        let center_pt = stage.center();
        let puck_r = (stage.width().min(stage.height()) * 0.42).clamp(120., 185.);

        // Orbit/tilt drag on the outer puck stage.
        let orbit = ui.ctx.interact(id.with("orbit"), stage, stage, layer, Sense::Drag);
        if orbit.held && !orbit.pressed {
            self.v.stem_tilt.x = (self.v.stem_tilt.x + orbit.delta.x * 0.008).clamp(-0.55, 0.55);
            self.v.stem_tilt.y = (self.v.stem_tilt.y - orbit.delta.y * 0.008).clamp(-0.55, 0.55);
        } else if !orbit.held {
            // Gently relax tilt toward a subtle 3D angle.
            self.v.stem_tilt.x *= 0.96;
            self.v.stem_tilt.y *= 0.96;
        }

        // Drop shadow + 3D extruded silicone puck body.
        let shadow_off = vec2(self.v.stem_tilt.x * -18., 14. + self.v.stem_tilt.y * 12.);
        ui.painter().fill(
            Rect::from_center_size(center_pt + shadow_off, Vec2::splat(puck_r * 2.04)),
            puck_r * 1.02,
            Color::BLACK.alpha(0.55),
        );
        // Bottom rim for 3D thickness.
        let rim_off = vec2(self.v.stem_tilt.x * -10., 8. - self.v.stem_tilt.y * 8.);
        ui.painter().fill(
            Rect::from_center_size(center_pt + rim_off, Vec2::splat(puck_r * 2.0)),
            puck_r,
            Color::hex(0x8a705b),
        );
        // Main soft-touch silicone face.
        let face_r = Rect::from_center_size(center_pt, Vec2::splat(puck_r * 2.0));
        ui.painter().fill(face_r, puck_r, Color::hex(0xc4a78f));
        ui.painter().stroke(face_r, puck_r, 1.5, Color::white(0.22));

        // 4 radial touch-sensitive LED light-bar sliders (Top=Vocals, Right=Drums, Bottom=Bass, Left=Other).
        let dirs: [(StemKind, [f32; 2], Color); 4] = [
            (StemKind::Vocals, [0., -1.], Color::hex(0xff5e57)),
            (StemKind::Drums, [1., 0.], Color::hex(0xffb84d)),
            (StemKind::Bass, [0., 1.], Color::hex(0x4cd964)),
            (StemKind::Other, [-1., 0.], Color::hex(0x5ac8fa)),
        ];

        for (kind, dir, led_color) in dirs {
            let idx = kind as usize;
            let (p_inner, _) = project_3d([dir[0] * 0.24, dir[1] * 0.24, 0.02], self.v.stem_tilt, center_pt, puck_r);
            let (p_outer, _) = project_3d([dir[0] * 0.86, dir[1] * 0.86, 0.02], self.v.stem_tilt, center_pt, puck_r);

            // Interactive hit box along the radial groove.
            let min_x = p_inner.x.min(p_outer.x) - 18.;
            let max_x = p_inner.x.max(p_outer.x) + 18.;
            let min_y = p_inner.y.min(p_outer.y) - 18.;
            let max_y = p_inner.y.max(p_outer.y) + 18.;
            let groove = Rect { min: vec2(min_x, min_y), max: vec2(max_x, max_y) };
            let r = ui.ctx.interact(id.with(("stem", idx)), groove, stage, layer, Sense::Drag);
            if r.held {
                if let Some(ptr) = ui.ctx.input.pointer {
                    let vx = p_outer.x - p_inner.x;
                    let vy = p_outer.y - p_inner.y;
                    let len_sq = (vx * vx + vy * vy).max(1.);
                    let proj = (((ptr.x - p_inner.x) * vx + (ptr.y - p_inner.y) * vy) / len_sq).clamp(0., 1.);
                    self.v.stem.levels[idx] = proj;
                    self.v.stem.muted[idx] = false;
                }
            } else if r.clicked() {
                self.v.stem.toggle_solo(kind);
            }

            // Draw 7 segmented LEDs along the groove.
            let gain = self.v.stem.effective_gain(kind);
            let segments = 7;
            for seg in 0..segments {
                let t = (seg as f32 + 0.5) / segments as f32;
                let pos = p_inner.lerp(p_outer, t);
                let lit = gain >= (seg as f32 + 0.25) / segments as f32;
                let dot_c = if lit { led_color } else { Color::hex(0x4b3b2f).alpha(0.65) };
                let dot_r = if lit { 5.2 } else { 4.2 };
                ui.painter().fill(Rect::from_center_size(pos, Vec2::splat(dot_r * 2.)), dot_r, dot_c);
            }

            // Stem label outside the rim.
            let (lbl_pt, _) = project_3d([dir[0] * 1.08, dir[1] * 1.08, 0.0], self.v.stem_tilt, center_pt, puck_r);
            let lbl_rect = Rect::from_center_size(lbl_pt, vec2(68., 18.));
            let state_tag = if self.v.stem.solo == Some(kind) {
                format!("{} (S)", kind.label())
            } else if self.v.stem.muted[idx] {
                format!("{} (M)", kind.label())
            } else {
                format!("{} {:.0}%", kind.label(), gain * 100.)
            };
            center(&mut ui, lbl_rect, &state_tag, 11.5, Weight::Semibold, WHITE);
        }

        // Center tactile Play/Pause button.
        let (play_pt, _) = project_3d([0., 0., 0.04], self.v.stem_tilt, center_pt, puck_r);
        let play_r = Rect::from_center_size(play_pt, Vec2::splat(44.));
        let play_hit = hit(&mut ui, "stem-play", play_r, tr("Play / Pause")).0;
        ui.painter().fill(play_r, 22., Color::hex(0xb3947b));
        ui.painter().stroke(play_r, 22., 1.2, Color::white(0.28));
        ui.painter().icon(
            play_pt,
            18.,
            if self.audio.is_on() { Icon::Pause } else { Icon::Play },
            Color::hex(0x2a1f18),
        );
        if play_hit.clicked() {
            self.toggle();
        }

        // Bottom hardware control strip: Speed, Reverse, Loop, FX, Reset.
        let bar = rect(card.left() + 20., card.bottom() - 62., card.width() - 40., 42.);
        let btn_w = (bar.width() - 32.) / 5.;
        let mut bx = bar.left();

        let speed_lbl = format!("{:.2}x", self.v.stem.speed);
        if pill(&mut ui, "stem-speed", rect(bx, bar.top(), btn_w, 36.), &speed_lbl, None, (self.v.stem.speed - 1.0).abs() > 0.01) {
            self.v.stem.speed = if self.v.stem.speed < 1.2 { 1.25 } else if self.v.stem.speed < 1.6 { 0.75 } else { 1.0 };
        }
        bx += btn_w + 8.;

        if pill(&mut ui, "stem-rev", rect(bx, bar.top(), btn_w, 36.), "Reverse", None, self.v.stem.reverse) {
            self.v.stem.reverse = !self.v.stem.reverse;
        }
        bx += btn_w + 8.;

        if pill(&mut ui, "stem-loop", rect(bx, bar.top(), btn_w, 36.), "Loop", None, self.v.stem.loop_state.active) {
            self.v.stem.loop_state.active = !self.v.stem.loop_state.active;
            if self.v.stem.loop_state.active {
                let pos = self.audio.position_ms;
                self.v.stem.loop_state.start_ms = pos;
                self.v.stem.loop_state.end_ms = pos + 4000;
            }
        }
        bx += btn_w + 8.;

        let fx_lbl = format!("FX: {}", self.v.stem.fx.label());
        if pill(&mut ui, "stem-fx", rect(bx, bar.top(), btn_w, 36.), &fx_lbl, None, self.v.stem.fx != StemFx::None) {
            self.v.stem.fx = self.v.stem.fx.next();
        }
        bx += btn_w + 8.;

        if pill(&mut ui, "stem-reset", rect(bx, bar.top(), btn_w, 36.), "Reset", None, false) {
            self.v.stem.reset();
        }
        if self.v.stem != before_stem {
            self.player.send(PlayerCommand::SetStem(self.v.stem.clone()));
        }
    }
}
