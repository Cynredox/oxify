// SPDX-License-Identifier: LicenseRef-Oxify-Stem-Attribution
// Copyright (c) 2027 Dhia / Cynredox (Oxify).
// Forks/modifications allowed; stripping this notice or rebranding as original work is prohibited (see LICENSE-STEM).

//! 1:1 interactive 3D-raycasted Oxify Stem hardware replica with 4 LEDs/groove & 30 color combos.

use super::*;
use oxify_core::stem_model::{self, StemModelKind};
use oxify_player::stem::{StemFx, StemKind};

const LED_CORE: u32 = 0xfff8eb;

/// Thick lenticular Z radius (~22mm / 70mm for strong 3D pebble volume).
const Z_RAD: f32 = 0.31;

#[derive(Clone, Copy)]
struct BodyFinish {
    name: &'static str,
    rgb: [f32; 3],
    sss: [f32; 3],
    frosted: bool,
}

const BODY_FINISHES: [BodyFinish; 5] = [
    BodyFinish { name: "Putty", rgb: [201., 170., 148.], sss: [217., 138., 108.], frosted: false },
    BodyFinish { name: "Frosted", rgb: [206., 208., 210.], sss: [235., 238., 242.], frosted: true },
    BodyFinish { name: "Obsidian", rgb: [42., 40., 44.], sss: [92., 88., 96.], frosted: false },
    BodyFinish { name: "Sand", rgb: [188., 158., 128.], sss: [214., 162., 118.], frosted: false },
    BodyFinish { name: "Sage", rgb: [142., 150., 132.], sss: [164., 178., 148.], frosted: false },
];

#[derive(Clone, Copy)]
struct LedPalette {
    name: &'static str,
    /// Inner -> outer 4-LED gradient colors
    stops: [u32; 4],
}

const LED_PALETTES: [LedPalette; 6] = [
    LedPalette { name: "Donda", stops: [0xff5a00, 0xff6a00, 0xff7e1a, 0x38a8ff] },
    LedPalette { name: "Prism", stops: [0x00f5a0, 0xdfffe8, 0xffb8d9, 0xff2e88] },
    LedPalette { name: "Ice", stops: [0x4ce0ff, 0xc8f4ff, 0xf2e4ff, 0xff3dff] },
    LedPalette { name: "Warm", stops: [0xffe7a8, 0xffefb8, 0xfff3c8, 0xfff6d6] },
    LedPalette { name: "Solar", stops: [0xff1e38, 0xff4b2b, 0xff8a1e, 0xffc400] },
    LedPalette { name: "Ultra", stops: [0x9d4edd, 0xc77dff, 0x72efdd, 0x00e5ff] },
];

#[derive(Clone, Copy)]
struct BgColor {
    name: &'static str,
    top: u32,
    bottom: u32,
    accent: u32,
}

const BG_COLORS: [BgColor; 6] = [
    BgColor { name: "Theme", top: 0x000000, bottom: 0x000000, accent: 0xffffff },
    BgColor { name: "Taupe", top: 0x2d2926, bottom: 0x1d1a19, accent: 0x4b433d },
    BgColor { name: "Slate", top: 0x262e3a, bottom: 0x171c24, accent: 0x3f4e63 },
    BgColor { name: "Obsidian", top: 0x1c1c1f, bottom: 0x111113, accent: 0x34343b },
    BgColor { name: "Forest", top: 0x1f2b25, bottom: 0x131b17, accent: 0x344a3f },
    BgColor { name: "Plum", top: 0x2d232c, bottom: 0x1b151a, accent: 0x4d3a4b },
];

const BG_SHAPES: [&str; 5] = ["None", "Glow", "Rings", "Grid", "Halo"];

/// Signed distance to a capsule/segment from `(ax, ay)` to `(bx, by)` with radius `r`.
#[inline]
fn sd_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt() - r
}

/// Rotates a 3D vector using precomputed `(cx, sx, cy, sy)` for `(lean.x, lean.y)`.
#[inline(always)]
fn rotate_sc(v: [f32; 3], cx: f32, sx: f32, cy: f32, sy: f32) -> [f32; 3] {
    let y1 = v[1] * cx - v[2] * sx;
    let z1 = v[1] * sx + v[2] * cx;
    let x2 = v[0] * cy + z1 * sy;
    let z2 = -v[0] * sy + z1 * cy;
    [x2, y1, z2]
}

/// Inverse-rotates a 3D vector using precomputed `(cx, sx, cy, sy)`.
#[inline(always)]
fn inv_rotate_sc(v: [f32; 3], cx: f32, sx: f32, cy: f32, sy: f32) -> [f32; 3] {
    let x1 = v[0] * cy - v[2] * sy;
    let z1 = v[0] * sy + v[2] * cy;
    let y2 = v[1] * cx + z1 * sx;
    let z2 = -v[1] * sx + z1 * cx;
    [x1, y2, z2]
}

/// Rotates a 3D vector by `(lean.x, lean.y)` (pitch around X, yaw around Y).
#[inline]
fn rotate_vec(v: [f32; 3], lean: Vec2) -> [f32; 3] {
    rotate_sc(v, lean.x.cos(), lean.x.sin(), lean.y.cos(), lean.y.sin())
}

/// Raycasts a true 3D oblate spheroid (`x^2 + y^2 + (z/Z_RAD)^2 = 1`) at `lean` tilt (multi-threaded).
/// Resting (`lean == Vec2::ZERO`) renders are cached on disk per shell finish for instant reopening.
fn raycast_stem_texture(ctx: &mut Context, lean: Vec2, body_idx: usize, size: u32) -> ImageId {
    let body_i = body_idx % BODY_FINISHES.len();
    let expected_len = (size as usize) * (size as usize) * 4;
    let is_resting = lean.x.abs() < 0.001 && lean.y.abs() < 0.001;
    let cache_path = is_resting.then(|| {
        stem_model::default_data_dir()
            .join("stems")
            .join(format!("puck_v1_{body_i}_{size}.rgba"))
    });
    if let Some(ref path) = cache_path {
        if let Ok(bytes) = std::fs::read(path) {
            if bytes.len() == expected_len {
                return ctx.add_image(size, size, bytes);
            }
        }
    }

    let body = BODY_FINISHES[body_i];
    let mut rgba = vec![0u8; expected_len];
    let inv = 2.0 / (size as f32 - 1.0);
    let cam_z = 3.4f32;
    let inv_cam_z = 1.0 / cam_z;
    let inv_z2 = 1.0 / (Z_RAD * Z_RAD);

    let (cx, sx) = (lean.x.cos(), lean.x.sin());
    let (cy, sy_r) = (lean.y.cos(), lean.y.sin());

    let (lx, ly, lz) = (-0.42f32, -0.50f32, 0.76f32);
    let l_len = (lx * lx + ly * ly + lz * lz).sqrt();
    let (lx, ly, lz) = (lx / l_len, ly / l_len, lz / l_len);

    let (hx, hy, hz) = (lx, ly, lz + 1.0);
    let h_len = (hx * hx + hy * hy + hz * hz).sqrt();
    let (hx, hy, hz) = (hx / h_len, hy / h_len, hz / h_len);

    let [base_r, base_g, base_b] = body.rgb;
    let [sss_r, sss_g, sss_b] = body.sss;

    let ro = inv_rotate_sc([0.0f32, 0.0f32, cam_z], cx, sx, cy, sy_r);
    let c_const = ro[0] * ro[0] + ro[1] * ro[1] + ro[2] * ro[2] * inv_z2 - 1.0;
    let dirs = [(0.0f32, -1.0f32), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
    let (spk_cos, spk_sin) = ((-2.38f32).cos(), (-2.38f32).sin());

    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let rows_per = (size as usize).div_ceil(threads).max(1);
    let row_bytes = (size as usize) * 4;

    std::thread::scope(|scope| {
        for (chunk_idx, chunk) in rgba.chunks_mut(rows_per * row_bytes).enumerate() {
            let y_start = chunk_idx * rows_per;
            scope.spawn(move || {
                for (local_y, row) in chunk.chunks_exact_mut(row_bytes).enumerate() {
                    let py = (y_start + local_y) as u32;
                    let sy = (py as f32 * inv - 1.0) * 1.10;
                    if sy * sy > 1.12 {
                        continue;
                    }
                    let sy_z = sy * inv_cam_z;
                    let x_lim = (1.12 - sy * sy).sqrt();
                    let px_min = (((x_lim * -1.0 / 1.10 + 1.0) / inv).floor() as i32).clamp(0, size as i32) as u32;
                    let px_max = (((x_lim / 1.10 + 1.0) / inv).ceil() as i32).clamp(0, size as i32) as u32;
                    for px in px_min..px_max {
                        let sx_v = (px as f32 * inv - 1.0) * 1.10;
                        let idx = (px as usize) * 4;

                        let sx_z = sx_v * inv_cam_z;
                        let rd_inv_len = 1.0 / (sx_z * sx_z + sy_z * sy_z + 1.0).sqrt();
                        let rd = inv_rotate_sc([sx_z * rd_inv_len, sy_z * rd_inv_len, -rd_inv_len], cx, sx, cy, sy_r);

                        let a = rd[0] * rd[0] + rd[1] * rd[1] + rd[2] * rd[2] * inv_z2;
                        let b = 2.0 * (ro[0] * rd[0] + ro[1] * rd[1] + ro[2] * rd[2] * inv_z2);
                        let disc = b * b - 4.0 * a * c_const;

                        if disc <= 0.0 {
                            continue;
                        }

                        let t = (-b - disc.sqrt()) / (2.0 * a);
                        let p = [ro[0] + t * rd[0], ro[1] + t * rd[1], ro[2] + t * rd[2]];
                        let alpha = (disc * 83.333336).clamp(0.0, 1.0);

                        let mut nx = p[0];
                        let mut ny = p[1];
                        let mut nz = p[2] * inv_z2;
                        let nlen = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-5);
                        nx /= nlen;
                        ny /= nlen;
                        nz /= nlen;

                        let mut ao = 1.0f32;
                        let mut dark_hole = 0.0f32;
                        let r2 = p[0] * p[0] + p[1] * p[1];

                        if p[2] > 0.05 {
                            let r = r2.sqrt();

                            // 1. Smaller central concave button dish (0.124R) + crisp debossed dome seam
                            let dish_r = 0.124;
                            if r < dish_r + 0.026 {
                                if r < dish_r {
                                    let bowl = (r / dish_r) * 0.24;
                                    if r > 1e-4 {
                                        nx -= (p[0] / r) * bowl;
                                        ny -= (p[1] / r) * bowl;
                                    }
                                    ao -= 0.05 * (1.0 - r / dish_r);
                                }
                                let seam = ((r - dish_r).abs() / 0.009).clamp(0.0, 1.0);
                                let seam_cut = 1.0 - seam * seam * (3.0 - 2.0 * seam);
                                ao -= 0.26 * seam_cut;
                            }

                            // 2. Four deep concave touch grooves (0.32R -> 0.87R) fading smoothly into the center
                            if r > 0.20 {
                                let half_w = 0.076;
                                let lip_w = 0.036;
                                let eps = 0.004;
                                let inner_fade = ((r - 0.27) / 0.17).clamp(0.0, 1.0);
                                let fade = inner_fade * inner_fade * (3.0 - 2.0 * inner_fade);
                                for (dx, dy) in dirs {
                                    let along = p[0] * dx + p[1] * dy;
                                    let perp = (p[0] * dy - p[1] * dx).abs();
                                    if along < 0.20 || perp > 0.13 {
                                        continue;
                                    }
                                    let d = sd_capsule(p[0], p[1], dx * 0.32, dy * 0.32, dx * 0.87, dy * 0.87, half_w);
                                    if d < lip_w && fade > 0.005 {
                                        let d_x = sd_capsule(p[0] + eps, p[1], dx * 0.32, dy * 0.32, dx * 0.87, dy * 0.87, half_w);
                                        let d_y = sd_capsule(p[0], p[1] + eps, dx * 0.32, dy * 0.32, dx * 0.87, dy * 0.87, half_w);
                                        let gx = (d_x - d) / eps;
                                        let gy = (d_y - d) / eps;

                                        if d < 0.0 {
                                            let wall = ((d + half_w) / half_w).clamp(0.0, 1.0);
                                            let wall_slope = wall * wall * 1.10 * fade;
                                            nx -= gx * wall_slope;
                                            ny -= gy * wall_slope;
                                            ao -= 0.25 * fade * (1.0 - (-d / half_w).clamp(0.0, 1.0) * 0.45);
                                        } else {
                                            let lip = (1.0 - d / lip_w).clamp(0.0, 1.0);
                                            let smooth_lip = lip * lip * (3.0 - 2.0 * lip) * fade;
                                            nx += gx * smooth_lip * 0.22;
                                            ny += gy * smooth_lip * 0.22;
                                        }
                                    }
                                    if body.frosted && d < 0.085 && d > 0.065 && fade > 0.15 {
                                        ao -= 0.08 * fade;
                                    }
                                }
                            }
                        }

                        if p[2].abs() < 0.19 && r2 > 0.60 {
                            let spk_dot = p[0] * spk_cos + p[1] * spk_sin;
                            let spk_da = p[1] * spk_cos - p[0] * spk_sin;
                            let spk_dz = p[2] - 0.04;
                            if spk_dot > 0.5 && spk_da.abs() < 0.24 && spk_dz.abs() < 0.14 {
                                let u = spk_da / 0.24;
                                let v = spk_dz / 0.14;
                                let uv2 = u * u + v * v;
                                if uv2 < 1.0 {
                                    if uv2 > 0.85 {
                                        ao -= 0.16;
                                    }
                                    let gu = (u * 2.2 + 2.0).fract() - 0.5;
                                    let gv = (v * 1.8 + 1.5).fract() - 0.5;
                                    if gu * gu + gv * gv < 0.095 && uv2 < 0.72 {
                                        dark_hole = 0.86;
                                    }
                                }
                            }

                            if p[0] > 0.65 && p[1].abs() < 0.30 && p[2].abs() < 0.08 {
                                let edge = ((p[1] / 0.30).powi(2) + (p[2] / 0.08).powi(2)).sqrt();
                                if (edge - 0.90).abs() < 0.09 {
                                    ao -= 0.22;
                                }
                            }

                            if p[1] < -0.65 && p[0].abs() < 0.16 && p[2].abs() < 0.07 {
                                let edge = ((p[0] / 0.16).powi(2) + (p[2] / 0.07).powi(2)).sqrt();
                                if (edge - 0.88).abs() < 0.10 {
                                    ao -= 0.22;
                                }
                            }
                            if p[1] > 0.65 && p[0].abs() < 0.14 && p[2].abs() < 0.055 {
                                dark_hole = dark_hole.max(0.88);
                            }
                        }

                        let nlen = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-5);
                        nx /= nlen;
                        ny /= nlen;
                        nz /= nlen;

                        let nw = rotate_sc([nx, ny, nz], cx, sx, cy, sy_r);
                        let ndotl = nw[0] * lx + nw[1] * ly + nw[2] * lz;
                        let wrap = ((ndotl + 0.38) / 1.38).clamp(0.0, 1.0);
                        let sss = ((1.0 - ndotl.abs()) * 0.36).clamp(0.0, 0.36);

                        let ndoth = (nw[0] * hx + nw[1] * hy + nw[2] * hz).clamp(0.0, 1.0);
                        let p2 = ndoth * ndoth;
                        let p4 = p2 * p2;
                        let p8 = p4 * p4;
                        let spec = (p8 * p8 * p2) * if body.frosted { 0.22 } else { 0.14 };
                        let omz = 1.0 - nw[2].clamp(0.0, 1.0);
                        let fresnel = (omz * omz) * if body.frosted { 0.26 } else { 0.18 };

                        let shade = (0.30 + 0.72 * wrap) * ao * (1.0 - dark_hole);
                        let r_col = (base_r * shade + sss_r * sss * 0.28 * (1.0 - dark_hole) + 255.0 * (spec + fresnel * 0.85) * (1.0 - dark_hole)).clamp(0.0, 255.0);
                        let g_col = (base_g * shade + sss_g * sss * 0.24 * (1.0 - dark_hole) + 245.0 * (spec + fresnel * 0.75) * (1.0 - dark_hole)).clamp(0.0, 255.0);
                        let b_col = (base_b * shade + sss_b * sss * 0.20 * (1.0 - dark_hole) + 235.0 * (spec + fresnel * 0.65) * (1.0 - dark_hole)).clamp(0.0, 255.0);

                        row[idx] = r_col as u8;
                        row[idx + 1] = g_col as u8;
                        row[idx + 2] = b_col as u8;
                        let final_a = if body.frosted { alpha * 0.88 } else { alpha };
                        row[idx + 3] = (final_a * 255.0) as u8;
                    }
                }
            });
        }
    });

    if let Some(path) = cache_path {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("rgba.tmp");
        if std::fs::write(&tmp, &rgba).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    ctx.add_image(size, size, rgba)
}

/// Projects a 3D point `(x, y, z)` in local puck space into 2D screen space matching `raycast_stem_texture`.
fn project_3d(p: [f32; 3], lean: Vec2, center: Vec2, radius: f32) -> Vec2 {
    let cam_z = 3.4f32;
    let pw = rotate_vec(p, lean);
    let scale = cam_z / (cam_z - pw[2]).max(1.2);
    vec2(center.x + pw[0] * radius * scale, center.y + pw[1] * radius * scale)
}

/// Draws a multi-stage subsurface-scattered glowing LED pip (completely invisible when unlit).
fn draw_sss_led(ui: &mut Ui, pos: Vec2, r: f32, color: Color) {
    ui.painter().fill(
        Rect::from_center_size(pos, Vec2::splat(r * 7.6)),
        r * 3.8,
        color.alpha(0.11),
    );
    ui.painter().fill(
        Rect::from_center_size(pos, Vec2::splat(r * 5.2)),
        r * 2.6,
        color.alpha(0.22),
    );
    ui.painter().fill(
        Rect::from_center_size(pos, Vec2::splat(r * 3.2)),
        r * 1.6,
        color.alpha(0.46),
    );
    ui.painter().fill(
        Rect::from_center_size(pos, Vec2::splat(r * 1.9)),
        r * 0.95,
        color.alpha(0.84),
    );
    ui.painter().fill(
        Rect::from_center_size(pos, Vec2::splat(r * 1.05)),
        r * 0.525,
        Color::hex(LED_CORE).alpha(0.95),
    );
}

impl Desk {
    /// Renders the 1:1 Oxify Stem modal when `self.v.stem_open` is true.
    pub(crate) fn stem_modal(&mut self, ctx: &mut Context) {
        if !self.extra.enable_stem || !self.v.stem_open {
            return;
        }
        let before_stem = self.v.stem.clone();
        let s = ctx.screen;
        let id = Id::new("oxify-stem-modal");
        let layer = ctx.layer(id, Order::Modal);

        let bg = ctx.interact(id.with("backdrop"), s, s, layer, Sense::Click);
        ctx.painter(layer, s).fill(s, 0., Color::BLACK.alpha(0.76));

        let card_w = (s.width() - 48.).clamp(560., 780.);
        let card_h = (s.height() - 48.).clamp(620., 840.);
        let card = Rect::from_center_size(s.center(), vec2(card_w, card_h));
        let mut ui = Ui::new(ctx, layer, id, card);
        // Match active theme (Spotify dark, Apple Music frosted veil, or Liquid Glass)
        if css::spotify() {
            ui.painter().fill(card, 24., Color::hex(0x181818));
            ui.painter().stroke(card, 24., 1., Color::white(0.08));
        } else if css::apple() {
            ui.painter().glass(&Glass::new(card, 24., Material::blur(56.0)));
            ui.painter().fill(card, 24., Color::gray(0.11).alpha(0.84));
            ui.painter().stroke(card, 24., 1., Color::white(0.14));
        } else {
            let mut m = ui.ctx.theme.thick;
            m.blur = m.blur.max(40.0);
            ui.painter().glass(&Glass::new(card, 24., m));
            ui.painter().fill(card, 24., Color::gray(0.08).alpha(0.58));
            ui.painter().stroke(card, 24., 1., Color::white(0.16));
        }

        let model_kind = StemModelKind::from_index(self.extra.stem_model);
        let data_dir = stem_model::default_data_dir();
        let any_model = stem_model::any_installed(&data_dir);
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
            .is_some_and(|t| {
                sep.ready_uri.lock().unwrap().as_deref() == Some(t.uri.as_str())
                    && *sep.ready_model.lock().unwrap() == Some(model_kind.index())
            });
        let model_installed = stem_model::is_installed(&data_dir, model_kind);
        let has_cache = self
            .audio
            .now_playing
            .as_ref()
            .is_some_and(|t| oxify_core::stem_infer::has_cached_stems(&data_dir, model_kind, &t.uri));

        // Header bar with unified Style settings button + optional Separate stems trigger
        let head = rect(card.left() + 28., card.top() + 22., card.width() - 56., 38.);
        text(&mut ui, head, "Oxify Stem", 22., Weight::Bold, WHITE);
        let close_r = rect(head.right() - 34., head.top() + 2., 34., 34.);
        let style_btn_r = rect(close_r.left() - 108., head.top() + 2., 98., 34.);
        if pill(&mut ui, "stem-style", style_btn_r, "Style", Some(Icon::Gear), self.v.stem_palette_open) {
            self.v.stem_palette_open = !self.v.stem_palette_open;
        }
        if model_installed && !sep_active && !sep_ready && !has_cache && self.audio.now_playing.is_some() {
            let sep_btn_r = rect(style_btn_r.left() - 156., head.top() + 2., 146., 34.);
            if pill(&mut ui, "stem-separate-now", sep_btn_r, "Separate stems", Some(Icon::Stem), false) {
                if let Some(t) = self.audio.now_playing.as_ref() {
                    self.v.stem_sep_requested = Some((t.uri.clone(), self.extra.stem_model));
                    self.player.send(PlayerCommand::SeparateStems {
                        data_dir: data_dir.clone(),
                        model_idx: self.extra.stem_model,
                    });
                }
            }
        }
        let outside = bg.clicked() && ui.ctx.input.pointer.is_some_and(|p| !card.contains(p));
        if icon(&mut ui, "stem-close", close_r, Icon::Close, tr("Close"), false) || outside {
            self.v.stem_open = false;
            return;
        }

        // Now-playing + model status subtitle
        let sub_r = rect(head.left(), head.bottom() + 4., head.width(), 22.);
        let track_label = self
            .audio
            .now_playing
            .as_ref()
            .map(|t| format!("{} — {}", t.title, t.artist_names))
            .unwrap_or_else(|| tr("No track playing").to_string());
        // Only auto-load from disk cache when already separated; fresh AI separation is opt-in via button.
        if has_cache && !sep_active && !sep_ready {
            if let Some(t) = self.audio.now_playing.as_ref() {
                let key = (t.uri.clone(), self.extra.stem_model);
                if self.v.stem_sep_requested.as_ref() != Some(&key) {
                    self.v.stem_sep_requested = Some(key);
                    self.player.send(PlayerCommand::SeparateStems {
                        data_dir: data_dir.clone(),
                        model_idx: self.extra.stem_model,
                    });
                }
            }
        }
        let sep_err = sep.error.lock().unwrap().clone();
        let sep_phase = sep.phase.lock().unwrap().clone();
        let model_badge = if sep_active {
            format!("{sep_phase} {sep_pct}%")
        } else if sep_ready {
            format!("{} · AI Stems Active", model_kind.label())
        } else if let Some(ref err) = sep_err {
            format!("AI Stems: {err}")
        } else if model_installed {
            model_kind.label().to_string()
        } else {
            "Real-time 4-band (download HTDemucs in Settings)".to_string()
        };
        let sub_text = format!("{track_label}  ·  {model_badge}");
        let sub_l = clamp(&mut ui, &sub_text, 12.5, Weight::Regular, sub_r.width(), 1);
        ui.painter().text(vec2(sub_r.left(), sub_r.center().y - sub_l.size.y * 0.5), &sub_l, muted_color());

        let mut stage_top = sub_r.bottom() + 14.;
        if sep_active {
            let pbox = rect(head.left(), stage_top, head.width(), 42.);
            ui.painter().fill(pbox, 12., Color::white(0.06));
            let label = if sep_pct > 0 {
                format!("{sep_phase}  {sep_pct}%")
            } else {
                sep_phase.clone()
            };
            text(&mut ui, rect(pbox.left() + 14., pbox.top() + 6., pbox.width() - 28., 16.), &label, 12., Weight::Semibold, WHITE);
            let bar_r = rect(pbox.left() + 14., pbox.top() + 27., pbox.width() - 28., 6.);
            ui.painter().fill(bar_r, 3., Color::white(0.14));
            let frac = if sep_pct > 0 {
                (sep_pct as f32 / 100.0).clamp(0.04, 1.0)
            } else {
                0.15
            };
            ui.painter().fill(rect(bar_r.left(), bar_r.top(), bar_r.width() * frac, bar_r.height()), 3., accent_color());
            stage_top = pbox.bottom() + 14.;
        }
        if self.v.stem_palette_open {
            let picker = rect(head.left(), stage_top, head.width(), 164.);
            ui.painter().fill(picker, 14., Color::white(0.06));
            // Row 1: Body finishes
            let mut bx = picker.left() + 14.;
            text(&mut ui, rect(bx, picker.top() + 14., 48., 24.), "Shell", 12., Weight::Semibold, muted_color());
            bx += 52.;
            for (i, b) in BODY_FINISHES.iter().enumerate() {
                let w = 74.;
                if pill(&mut ui, ("stem-body", i), rect(bx, picker.top() + 12., w, 28.), b.name, None, self.extra.stem_body == i) {
                    self.extra.stem_body = i;
                    self.save();
                }
                bx += w + 8.;
            }
            // Row 2: LED palettes
            let mut lx = picker.left() + 14.;
            text(&mut ui, rect(lx, picker.top() + 50., 48., 24.), "LEDs", 12., Weight::Semibold, muted_color());
            lx += 52.;
            for (i, p) in LED_PALETTES.iter().enumerate() {
                let w = 66.;
                if pill(&mut ui, ("stem-led", i), rect(lx, picker.top() + 48., w, 28.), p.name, None, self.extra.stem_led == i) {
                    self.extra.stem_led = i;
                    self.save();
                }
                lx += w + 8.;
            }
            // Row 3: Backdrop colors
            let mut cx = picker.left() + 14.;
            text(&mut ui, rect(cx, picker.top() + 86., 48., 24.), "Bg", 12., Weight::Semibold, muted_color());
            cx += 52.;
            for (i, c) in BG_COLORS.iter().enumerate() {
                let w = 66.;
                if pill(&mut ui, ("stem-bgc", i), rect(cx, picker.top() + 84., w, 28.), c.name, None, self.extra.stem_bg_color == i) {
                    self.extra.stem_bg_color = i;
                    self.save();
                }
                cx += w + 8.;
            }
            // Row 4: Backdrop shapes
            let mut sx = picker.left() + 14.;
            text(&mut ui, rect(sx, picker.top() + 122., 48., 24.), "Shape", 12., Weight::Semibold, muted_color());
            sx += 52.;
            for (i, name) in BG_SHAPES.iter().enumerate() {
                let w = 74.;
                if pill(&mut ui, ("stem-bgs", i), rect(sx, picker.top() + 120., w, 28.), name, None, self.extra.stem_bg_shape == i) {
                    self.extra.stem_bg_shape = i;
                    self.save();
                }
                sx += w + 8.;
            }
            stage_top = picker.bottom() + 14.;
        } else if !any_model {
            let banner = rect(head.left(), stage_top, head.width(), 30.);
            ui.painter().fill(banner, 8., Color::hex(0xffb84d).alpha(0.14));
            text(
                &mut ui,
                rect(banner.left() + 14., banner.top() + 5., banner.width() - 28., 20.),
                "Tip: Download a neural model in Settings → Oxify Stem for full AI stem separation.",
                12.,
                Weight::Medium,
                Color::hex(0xffb84d),
            );
            stage_top = banner.bottom() + 14.;
        }

        // Bottom stack layout (measured bottom-up so spacing stays even at every window size)
        let content_x = card.left() + 28.;
        let content_w = card.width() - 56.;
        let tip_text = "Tip: Don't worry if the bass sounds quiet — many songs have very little bass. Try Queen's \"Another One Bites the Dust\" to hear it clearly!";
        let tip_layout = clamp(&mut ui, tip_text, 11.5, Weight::Regular, content_w, 2);
        let tip_h = tip_layout.size.y;

        let bar_h = 42.;
        let bar = rect(content_x, card.bottom() - 22. - bar_h, content_w, bar_h);
        let deck_row = rect(content_x, bar.top() - 10. - 28., content_w, 28.);
        let tip_r = rect(content_x, deck_row.top() - 10. - tip_h, content_w, tip_h);
        let row = rect(content_x, tip_r.top() - 6. - 30., content_w, 30.);
        let vol_r = rect(content_x, row.top() - 12. - 34., content_w, 34.);
        let stage_bottom = vol_r.top() - 14.;

        // 3D Lenticular Pebble Stage
        let stage = rect(
            content_x,
            stage_top,
            content_w,
            (stage_bottom - stage_top).max(120.),
        );
        let center_pt = stage.center();
        let puck_r = (stage.width().min(stage.height()) * 0.44).clamp(140., 245.);

        let bg_idx = self.extra.stem_bg_color % BG_COLORS.len();
        let bg_c = BG_COLORS[bg_idx];
        let accent = if bg_idx == 0 {
            accent_color()
        } else {
            Color::hex(bg_c.accent)
        };
        if bg_idx == 0 {
            let (top, bot) = if css::spotify() {
                (Color::hex(0x1f1f1f), Color::hex(0x121212))
            } else if css::apple() {
                (Color::white(0.06), Color::black(0.18))
            } else {
                (Color::white(0.05), Color::black(0.16))
            };
            ui.painter().gradient(stage, 18., top, bot, vec2(0., 1.));
        } else {
            ui.painter().gradient(
                stage,
                18.,
                Color::hex(bg_c.top),
                Color::hex(bg_c.bottom),
                vec2(0., 1.),
            );
        }
        ui.in_rect("stem-bg-shape", stage, |ui| {
            ui.clip = ui.clip.intersect(stage);
            match self.extra.stem_bg_shape % BG_SHAPES.len() {
                1 => {
                    // Centered soft radial glow behind the puck
                    ui.painter().fill(
                        Rect::from_center_size(center_pt, Vec2::splat(puck_r * 2.45)),
                        puck_r * 1.225,
                        accent.alpha(0.28),
                    );
                }
                2 => {
                    // Concentric sonic rings centered on the puck (clamped inside stage)
                    let max_d = stage.width().min(stage.height()) - 12.;
                    for mult in [2.15, 2.45, 2.75] {
                        let d = (puck_r * mult).min(max_d);
                        ui.painter().stroke(
                            Rect::from_center_size(center_pt, Vec2::splat(d)),
                            d * 0.5,
                            1.2,
                            accent.alpha(0.38),
                        );
                    }
                }
                3 => {
                    // Subtle studio grid centered on the puck
                    let step = 28.0;
                    let mut x = center_pt.x - (center_pt.x - stage.left()).div_euclid(step) * step;
                    while x < stage.right() {
                        ui.painter().line(vec2(x, stage.top()), vec2(x, stage.bottom()), 1.0, accent.alpha(0.22));
                        x += step;
                    }
                    let mut y = center_pt.y - (center_pt.y - stage.top()).div_euclid(step) * step;
                    while y < stage.bottom() {
                        ui.painter().line(vec2(stage.left(), y), vec2(stage.right(), y), 1.0, accent.alpha(0.22));
                        y += step;
                    }
                }
                4 => {
                    // Soft rounded halo frame
                    let halo = Rect::from_center_size(center_pt, Vec2::splat(puck_r * 2.38));
                    ui.painter().fill(halo, 38., accent.alpha(0.24));
                    ui.painter().stroke(halo, 38., 1.2, Color::white(0.08));
                }
                _ => {}
            }
        });

        let orbit = ui.ctx.interact(id.with("orbit"), stage, stage, layer, Sense::Drag);
        if orbit.held && !orbit.pressed {
            let dx = orbit.delta.x.clamp(-40., 40.);
            let dy = orbit.delta.y.clamp(-40., 40.);
            self.v.stem_tilt.x = (self.v.stem_tilt.x - dy * 0.006).clamp(-0.58, 0.58);
            self.v.stem_tilt.y = (self.v.stem_tilt.y + dx * 0.006).clamp(-0.58, 0.58);
            let target_vel = vec2(-dy * 0.004, dx * 0.004);
            self.v.stem_tilt_vel = self.v.stem_tilt_vel.lerp(target_vel, 0.45);
            self.v.stem_tilt_vel.x = self.v.stem_tilt_vel.x.clamp(-0.08, 0.08);
            self.v.stem_tilt_vel.y = self.v.stem_tilt_vel.y.clamp(-0.08, 0.08);
        } else if !orbit.held {
            let k = 0.16;
            let damp = 0.72;
            let ax = -k * self.v.stem_tilt.x;
            let ay = -k * self.v.stem_tilt.y;
            self.v.stem_tilt_vel.x = ((self.v.stem_tilt_vel.x + ax) * damp).clamp(-0.10, 0.10);
            self.v.stem_tilt_vel.y = ((self.v.stem_tilt_vel.y + ay) * damp).clamp(-0.10, 0.10);
            self.v.stem_tilt.x = (self.v.stem_tilt.x + self.v.stem_tilt_vel.x).clamp(-0.68, 0.68);
            self.v.stem_tilt.y = (self.v.stem_tilt.y + self.v.stem_tilt_vel.y).clamp(-0.68, 0.68);
            if self.v.stem_tilt.length() > 0.001 || self.v.stem_tilt_vel.length() > 0.001 {
                ui.ctx.request_repaint();
            } else {
                self.v.stem_tilt = Vec2::ZERO;
                self.v.stem_tilt_vel = Vec2::ZERO;
            }
        }

        // Crisp 1080x1080 on both resting (disk-cached) and tilting (optimized multi-core raycaster)
        let style_key = (self.extra.stem_body, self.extra.stem_led);
        let target_res: u32 = 1080;
        let is_resting = self.v.stem_tilt.x.abs() < 0.001 && self.v.stem_tilt.y.abs() < 0.001;
        let was_resting = self.v.stem_last_tilt.x.abs() < 0.001 && self.v.stem_last_tilt.y.abs() < 0.001;
        let tilt_delta = (self.v.stem_tilt - self.v.stem_last_tilt).length();
        let needs_render = self.v.stem_tex.is_none()
            || self.v.stem_last_style != style_key
            || (is_resting && !was_resting)
            || (!is_resting && tilt_delta > 0.012);
        if needs_render {
            if let Some(old) = self.v.stem_tex.take() {
                ui.ctx.remove_image(old);
            }
            let id = raycast_stem_texture(ui.ctx, self.v.stem_tilt, self.extra.stem_body, target_res);
            self.v.stem_tex = Some(id);
            self.v.stem_last_tilt = self.v.stem_tilt;
            self.v.stem_last_style = style_key;
        }
        let tex = self.v.stem_tex.expect("just rendered");

        // Dynamic GPU drop shadow
        let shadow_shift = vec2(self.v.stem_tilt.y * -24., 18. + self.v.stem_tilt.x * 20.);
        let shadow_rect = Rect::from_center_size(
            center_pt + shadow_shift,
            vec2(puck_r * 2.0 * self.v.stem_tilt.y.cos().max(0.75), puck_r * 2.0 * self.v.stem_tilt.x.cos().max(0.75)),
        );
        ui.painter().shadow(shadow_rect, puck_r, 34., Color::BLACK.alpha(0.65));

        let tex_rect = Rect::from_center_size(center_pt, Vec2::splat(puck_r * 2.20));
        ui.painter().image(tex_rect, 0., tex, rect(0., 0., 1., 1.), Color::WHITE);

        // Flush perimeter buttons (only active once stems are separated)
        if sep_ready {
            let perim_btns: [(&str, f32); 5] = [
                ("vol-minus", -142f32.to_radians()),
                ("vol-plus", -38f32.to_radians()),
                ("prev", 142f32.to_radians()),
                ("next", 38f32.to_radians()),
                ("power", -90f32.to_radians()),
            ];
            for (tag, ang) in perim_btns {
                let pt = project_3d([ang.cos() * 0.96, ang.sin() * 0.96, 0.0], self.v.stem_tilt, center_pt, puck_r);
                let b = Rect::from_center_size(pt, vec2(22., 14.));
                let (r, _) = hit(&mut ui, ("stem-edge", tag), b, tag);
                if r.clicked() {
                    match tag {
                        "vol-minus" => self.player.set_volume((self.audio.volume - 0.08).max(0.0)),
                        "vol-plus" => self.player.set_volume((self.audio.volume + 0.08).min(1.0)),
                        "prev" => self.skip(-1),
                        "next" => self.skip(1),
                        "power" => self.v.stem.reset(),
                        _ => {}
                    }
                }
            }
        }

        // Four radial touch-sensitive grooves: restricted/dimmed until stems are separated
        let palette = LED_PALETTES[self.extra.stem_led % LED_PALETTES.len()];
        let dirs: [(StemKind, [f32; 2]); 4] = [
            (StemKind::Vocals, [0., -1.]),
            (StemKind::Drums, [1., 0.]),
            (StemKind::Bass, [0., 1.]),
            (StemKind::Other, [-1., 0.]),
        ];

        for (kind, dir) in dirs {
            let idx = kind as usize;
            let p_inner = project_3d([dir[0] * 0.30, dir[1] * 0.30, Z_RAD * 0.82], self.v.stem_tilt, center_pt, puck_r);
            let p_outer = project_3d([dir[0] * 0.87, dir[1] * 0.87, Z_RAD * 0.42], self.v.stem_tilt, center_pt, puck_r);
            let half_w = puck_r * 0.084;

            let pad = half_w + 4.;
            let groove = Rect {
                min: vec2(p_inner.x.min(p_outer.x) - pad, p_inner.y.min(p_outer.y) - pad),
                max: vec2(p_inner.x.max(p_outer.x) + pad, p_inner.y.max(p_outer.y) + pad),
            };
            if sep_ready {
                let r = ui.ctx.interact(id.with(("stem", idx)), groove, stage, layer, Sense::Drag);
                if r.pressed {
                    self.v.stem_groove_drag = Some((idx, 0.0));
                }
                if r.held {
                    if let Some((drag_idx, dist)) = self.v.stem_groove_drag.as_mut() {
                        if *drag_idx == idx {
                            *dist += r.delta.length();
                            if *dist > 3.0 {
                                if let Some(ptr) = r.pointer {
                                    let vx = p_outer.x - p_inner.x;
                                    let vy = p_outer.y - p_inner.y;
                                    let len_sq = (vx * vx + vy * vy).max(1.);
                                    let proj = (((ptr.x - p_inner.x) * vx + (ptr.y - p_inner.y) * vy) / len_sq).clamp(0., 1.);
                                    self.v.stem.levels[idx] = proj;
                                    self.v.stem.muted[idx] = false;
                                }
                            }
                        }
                    }
                } else if r.released {
                    let dragged = self
                        .v
                        .stem_groove_drag
                        .take()
                        .is_some_and(|(drag_idx, dist)| drag_idx == idx && dist > 3.0);
                    if r.clicked() && !dragged {
                        self.v.stem.toggle_solo(kind);
                    }
                }
                if r.hovered {
                    let gain = self.v.stem.effective_gain(kind);
                    tooltip(ui.ctx, r.id, groove, &format!("{}: {:.0}%", kind.label(), gain * 100.));
                }
            } else {
                let r = ui.ctx.interact(id.with(("stem-locked", idx)), groove, stage, layer, Sense::Hover);
                if r.hovered {
                    tooltip(ui.ctx, r.id, groove, &format!("{}: Separate stems first", kind.label()));
                }
            }

            // 4 subsurface-scattered LED pips per groove (dimmed neutral when unseparated)
            let gain = if sep_ready { self.v.stem.effective_gain(kind) } else { 1.0 };
            let segments = 4usize;
            let active_count = (gain * segments as f32).round() as usize;
            let pip_r = (puck_r * 0.036).clamp(4.4, 7.0);
            let mut prev: Option<(Vec2, Color)> = None;
            for seg in 0..segments {
                if seg >= active_count {
                    continue;
                }
                let t = (seg as f32 + 0.5) / segments as f32;
                let rad = 0.36 + t * (0.81 - 0.36);
                let z = Z_RAD * (1.0 - rad * rad).max(0.0).sqrt() * 0.88;
                let pos = project_3d([dir[0] * rad, dir[1] * rad, z], self.v.stem_tilt, center_pt, puck_r);
                if !sep_ready {
                    ui.painter().fill(
                        Rect::from_center_size(pos, Vec2::splat(pip_r * 1.8)),
                        pip_r * 0.9,
                        Color::gray(0.55).alpha(0.18),
                    );
                    continue;
                }
                let c = if self.v.stem.solo == Some(kind) {
                    Color::hex(0x38a8ff)
                } else {
                    Color::hex(palette.stops[seg])
                };
                if let Some((pp, pc)) = prev {
                    let mid = pp.lerp(pos, 0.5);
                    let mc = pc.lerp(c, 0.5);
                    ui.painter().fill(
                        Rect::from_center_size(mid, Vec2::splat(pip_r * 4.4)),
                        pip_r * 2.2,
                        mc.alpha(0.20),
                    );
                }
                draw_sss_led(&mut ui, pos, pip_r, c);
                prev = Some((pos, c));
            }
        }

        // Central concave button dish (smaller, 0.25R diameter, clean gap from grooves)
        let play_pt = project_3d([0., 0., Z_RAD * 0.94], self.v.stem_tilt, center_pt, puck_r);
        let dish_d = puck_r * 0.25;
        let play_r = Rect::from_center_size(play_pt, Vec2::splat(dish_d));
        let play_hit = ui.ctx.interact(id.with("stem-play"), play_r, stage, layer, Sense::Click);
        if play_hit.hovered {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
            tooltip(ui.ctx, play_hit.id, play_r, tr("Play / Pause"));
        }
        if play_hit.clicked() {
            self.toggle();
        }

        // The same volume control as the player bar, so the level can be set from here.
        self.volume(&mut ui, vol_r);

        // Bass boost: on or off, and how strong. It only acts while the bass is left too exposed.
        let shared = oxify_player::stem::StemShared::global();
        let mut on = !self.extra.no_stem_bass_boost;
        let mut strength = self.extra.stem_bass_boost.unwrap_or(0.6);
        let toggle_r = rect(row.left(), row.top(), 132., 30.);
        let label = if on { "Bass boost: On" } else { "Bass boost: Off" };
        let mut changed = false;
        if pill(&mut ui, "stem-bass-boost", toggle_r, label, None, on) {
            on = !on;
            changed = true;
        }
        let status_w = 92.;
        let slider_r = rect(toggle_r.right() + 14., row.top() + 4., (row.width() - toggle_r.width() - status_w - 28.).max(60.), 22.);
        let slid = ui.in_rect("stem-bass-strength", slider_r, |ui| {
            ui.add(Slider::new(&mut strength, 0.0..=1.0).scale(0.55).width(slider_r.width()).tint(accent).track_color(Color::white(0.18)))
        });
        ui.ctx.access_label(slid.id, "Bass boost strength");
        changed |= slid.changed();
        if changed {
            self.extra.no_stem_bass_boost = !on;
            self.extra.stem_bass_boost = Some(strength);
            shared.set_bass_boost(if on { strength } else { 0.0 });
        }
        // Written once the drag ends, not on every step of it.
        if slid.released || (changed && !slid.held) {
            self.save();
        }
        let active = shared.bass_boost_active();
        let status = if !on {
            "Off".to_string()
        } else if sep_ready && active > 0.02 {
            format!("Boosting {:.0}%", active * 100.)
        } else {
            "Standing by".to_string()
        };
        text(&mut ui, rect(row.right() - status_w, row.top() + 5., status_w, 22.), &status, 12., Weight::Semibold, muted_color());
        if on && sep_ready {
            ui.ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Friendly bass tip tucked cleanly under the bass boost row
        ui.painter().text(tip_r.min, &tip_layout, muted_color());

        // Bottom hardware control strip: Speed, Reverse, Loop, FX, Reset (dimmed & disabled when unseparated)
        let btn_w = (bar.width() - 48.) / 5.;
        let mut bx = bar.left();
        let was_enabled = ui.enabled;
        let was_opacity = ui.opacity;
        ui.enabled = was_enabled && sep_ready;
        if !sep_ready {
            ui.opacity = was_opacity * 0.38;
        }

        // DJ Deck fine-tuning row: continuous Speed, FX depth / Filter sweep, and Loop length
        let gap = 12.;
        let loop_len_w = 56.;
        let half_w = (deck_row.width() - loop_len_w - gap * 2.) * 0.5;
        let spd_lbl_w = 46.;
        let spd_val_w = 42.;
        let spd_slider_r = rect(
            deck_row.left() + spd_lbl_w,
            deck_row.top() + 3.,
            (half_w - spd_lbl_w - spd_val_w - 8.).max(40.),
            22.,
        );
        text(&mut ui, rect(deck_row.left(), deck_row.top() + 4., spd_lbl_w, 20.), "Speed", 11.5, Weight::Semibold, muted_color());
        let mut speed = self.v.stem.speed;
        let spd_slid = ui.in_rect("stem-speed-slider", spd_slider_r, |ui| {
            ui.add(Slider::new(&mut speed, 0.5..=2.0).scale(0.55).width(spd_slider_r.width()).tint(accent).track_color(Color::white(0.18)))
        });
        ui.ctx.access_label(spd_slid.id, "Deck speed");
        if spd_slid.changed() && sep_ready {
            // Snap gently near 1.00x
            self.v.stem.speed = if (speed - 1.0).abs() < 0.03 { 1.0 } else { (speed * 20.0).round() / 20.0 };
        }
        text(
            &mut ui,
            rect(spd_slider_r.right() + 6., deck_row.top() + 4., spd_val_w, 20.),
            &format!("{:.2}x", self.v.stem.speed),
            11.5,
            Weight::Semibold,
            muted_color(),
        );

        let fx_x = deck_row.left() + half_w + gap;
        let fx_lbl_w = 24.;
        let fx_val_w = 46.;
        let fx_slider_r = rect(
            fx_x + fx_lbl_w,
            deck_row.top() + 3.,
            (half_w - fx_lbl_w - fx_val_w - 8.).max(40.),
            22.,
        );
        text(&mut ui, rect(fx_x, deck_row.top() + 4., fx_lbl_w, 20.), "FX", 11.5, Weight::Semibold, muted_color());
        let mut fx_amt = self.v.stem.fx_amount;
        let fx_slid = ui.in_rect("stem-fx-slider", fx_slider_r, |ui| {
            ui.add(Slider::new(&mut fx_amt, 0.0..=1.0).scale(0.55).width(fx_slider_r.width()).tint(accent).track_color(Color::white(0.18)))
        });
        ui.ctx.access_label(fx_slid.id, "FX depth");
        if fx_slid.changed() && sep_ready {
            self.v.stem.fx_amount = if self.v.stem.fx == StemFx::Filter && (fx_amt - 0.5).abs() < 0.04 {
                0.5
            } else {
                fx_amt
            };
        }
        let fx_val_txt = match self.v.stem.fx {
            StemFx::None => "Off".to_string(),
            StemFx::Filter => {
                if self.v.stem.fx_amount < 0.48 {
                    format!("LP {:.0}%", (0.48 - self.v.stem.fx_amount) / 0.48 * 100.)
                } else if self.v.stem.fx_amount > 0.52 {
                    format!("HP {:.0}%", (self.v.stem.fx_amount - 0.52) / 0.48 * 100.)
                } else {
                    "Flat".to_string()
                }
            }
            _ => format!("{:.0}%", self.v.stem.fx_amount * 100.),
        };
        text(
            &mut ui,
            rect(fx_slider_r.right() + 6., deck_row.top() + 4., fx_val_w, 20.),
            &fx_val_txt,
            11.5,
            Weight::Semibold,
            muted_color(),
        );

        let cur_loop_ms = if self.v.stem.loop_state.end_ms > self.v.stem.loop_state.start_ms {
            self.v.stem.loop_state.end_ms - self.v.stem.loop_state.start_ms
        } else {
            4000
        };
        let loop_len_lbl = format!("{}s", (cur_loop_ms / 1000).max(1));
        let loop_len_r = rect(deck_row.right() - loop_len_w, deck_row.top(), loop_len_w, 28.);
        if pill(&mut ui, "stem-loop-len", loop_len_r, &loop_len_lbl, None, self.v.stem.loop_state.active) && sep_ready {
            let next_ms = match cur_loop_ms {
                0..=2500 => 4000,
                2501..=5000 => 8000,
                5001..=9000 => 1000,
                _ => 2000,
            };
            let dur = self.audio.duration_ms.max(next_ms);
            let start = if self.v.stem.loop_state.active {
                self.v.stem.loop_state.start_ms.min(dur.saturating_sub(next_ms))
            } else {
                self.audio.position_ms.min(dur.saturating_sub(next_ms))
            };
            self.v.stem.loop_state.start_ms = start;
            self.v.stem.loop_state.end_ms = (start + next_ms).min(dur.max(1000));
        }

        let speed_lbl = format!("{:.2}x", self.v.stem.speed);
        if pill(&mut ui, "stem-speed", rect(bx, bar.top(), btn_w, 42.), &speed_lbl, None, (self.v.stem.speed - 1.0).abs() > 0.01) && sep_ready {
            self.v.stem.speed = if (self.v.stem.speed - 1.0).abs() < 0.05 {
                1.25
            } else if (self.v.stem.speed - 1.25).abs() < 0.05 {
                1.5
            } else if (self.v.stem.speed - 1.5).abs() < 0.05 {
                0.75
            } else {
                1.0
            };
        }
        bx += btn_w + 12.;

        if pill(&mut ui, "stem-rev", rect(bx, bar.top(), btn_w, 42.), "Reverse", None, self.v.stem.reverse) && sep_ready {
            self.v.stem.reverse = !self.v.stem.reverse;
        }
        bx += btn_w + 12.;

        if pill(&mut ui, "stem-loop", rect(bx, bar.top(), btn_w, 42.), "Loop", None, self.v.stem.loop_state.active) && sep_ready {
            self.v.stem.loop_state.active = !self.v.stem.loop_state.active;
            if self.v.stem.loop_state.active {
                let dur = self.audio.duration_ms;
                let pos = self.audio.position_ms;
                let len = cur_loop_ms.clamp(1000, 16_000);
                if dur > len {
                    let start = pos.min(dur - len);
                    self.v.stem.loop_state.start_ms = start;
                    self.v.stem.loop_state.end_ms = start + len;
                } else {
                    self.v.stem.loop_state.start_ms = 0;
                    self.v.stem.loop_state.end_ms = dur.max(1000);
                }
            }
        }
        bx += btn_w + 12.;

        let fx_lbl = format!("FX: {}", self.v.stem.fx.label());
        if pill(&mut ui, "stem-fx", rect(bx, bar.top(), btn_w, 42.), &fx_lbl, None, self.v.stem.fx != StemFx::None) && sep_ready {
            self.v.stem.fx = self.v.stem.fx.next();
        }
        bx += btn_w + 12.;

        if pill(&mut ui, "stem-reset", rect(bx, bar.top(), btn_w, 42.), "Reset", None, false) && sep_ready {
            self.v.stem.reset();
        }
        ui.enabled = was_enabled;
        ui.opacity = was_opacity;
        if self.v.stem != before_stem {
            self.player.send(PlayerCommand::SetStem(self.v.stem.clone()));
        }
    }
}
