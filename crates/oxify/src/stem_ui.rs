// SPDX-License-Identifier: LicenseRef-Oxify-Stem-Attribution
// Copyright (c) 2027 Dhia / Cynredox (Oxify).
// Forks/modifications allowed; stripping this notice or rebranding as original work is prohibited (see LICENSE-STEM).

//! 1:1 interactive 3D-raycasted Oxify Stem hardware replica with 4 LEDs/groove & 30 color combos.

use super::*;
use oxify_core::stem_model::{self, StemModelKind};
use oxify_player::stem::{StemFx, StemKind, StemPreset};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LED_CORE: u32 = 0xfff8eb;

/// Tracks async remix export status so the modal can surface completion or failure.
static REMIX_SAVE_STATUS: Mutex<Option<(String, bool, Instant)>> = Mutex::new(None);

fn set_remix_status(msg: impl Into<String>, done: bool) {
    if let Ok(mut guard) = REMIX_SAVE_STATUS.lock() {
        *guard = Some((msg.into(), done, Instant::now()));
    }
}

fn current_remix_status() -> Option<(String, bool)> {
    let mut guard = REMIX_SAVE_STATUS.lock().ok()?;
    let (msg, done, at) = guard.as_ref()?;
    if *done && at.elapsed() > Duration::from_secs(4) {
        *guard = None;
        return None;
    }
    Some((msg.clone(), *done))
}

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

const LED_PALETTES: [LedPalette; 10] = [
    LedPalette { name: "Donda", stops: [0xff5a00, 0xff6a00, 0xff7e1a, 0x38a8ff] },
    LedPalette { name: "Prism", stops: [0x00f5a0, 0xdfffe8, 0xffb8d9, 0xff2e88] },
    LedPalette { name: "Ice", stops: [0x4ce0ff, 0xc8f4ff, 0xf2e4ff, 0xff3dff] },
    LedPalette { name: "Warm", stops: [0xffe7a8, 0xffefb8, 0xfff3c8, 0xfff6d6] },
    LedPalette { name: "Solar", stops: [0xff1e38, 0xff4b2b, 0xff8a1e, 0xffc400] },
    LedPalette { name: "Ultra", stops: [0x9d4edd, 0xc77dff, 0x72efdd, 0x00e5ff] },
    LedPalette { name: "Mint", stops: [0x00e5a3, 0x52f2c8, 0xb8fff0, 0xffffff] },
    LedPalette { name: "Amber", stops: [0xff3d00, 0xff7b00, 0xffb703, 0xffe599] },
    LedPalette { name: "Cobalt", stops: [0x2563eb, 0x3b82f6, 0x60a5fa, 0xe0f2fe] },
    LedPalette { name: "Neon", stops: [0xff007f, 0xff4ecd, 0x70d6ff, 0x00f5d4] },
];

#[derive(Clone, Copy)]
struct BgColor {
    name: &'static str,
    top: u32,
    bottom: u32,
    accent: u32,
}

const BG_COLORS: [BgColor; 11] = [
    BgColor { name: "Theme", top: 0x26262a, bottom: 0x131316, accent: 0x52525b },
    BgColor { name: "Taupe", top: 0x4b423c, bottom: 0x2b2522, accent: 0x7a6c63 },
    BgColor { name: "Slate", top: 0x3b4859, bottom: 0x202731, accent: 0x677f9e },
    BgColor { name: "Obsidian", top: 0x28282d, bottom: 0x141417, accent: 0x484852 },
    BgColor { name: "Forest", top: 0x2e4138, bottom: 0x19241e, accent: 0x547867 },
    BgColor { name: "Plum", top: 0x453443, bottom: 0x241a23, accent: 0x785974 },
    BgColor { name: "Chalk", top: 0xe6e3de, bottom: 0xc2bdb6, accent: 0x8a837a },
    BgColor { name: "Linen", top: 0xdccbb8, bottom: 0xb59f88, accent: 0x8c735a },
    BgColor { name: "Sky", top: 0xbcd0e2, bottom: 0x89a3bd, accent: 0x5c7b99 },
    BgColor { name: "Sage", top: 0xc5d1c0, bottom: 0x95a68e, accent: 0x687a61 },
    BgColor { name: "Blush", top: 0xdfc4c8, bottom: 0xb59398, accent: 0x8a656b },
];

const BG_SHAPES: [&str; 5] = ["Cyc", "Plinth", "Desk", "Alcove", "Slab"];

#[derive(Clone, Copy)]
struct StylePreset {
    name: &'static str,
    body: usize,
    led: usize,
    bg_color: usize,
    bg_shape: usize,
}

const STYLE_PRESETS: [StylePreset; 5] = [
    StylePreset { name: "Kanye", body: 0, led: 0, bg_color: 6, bg_shape: 0 },
    StylePreset { name: "Frost", body: 1, led: 2, bg_color: 8, bg_shape: 1 },
    StylePreset { name: "Studio", body: 3, led: 3, bg_color: 7, bg_shape: 2 },
    StylePreset { name: "Midnight", body: 2, led: 5, bg_color: 3, bg_shape: 3 },
    StylePreset { name: "Sunset", body: 4, led: 4, bg_color: 1, bg_shape: 4 },
];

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

/// Fast deterministic 2D value noise in `[0.0, 1.0]` for subtle soft-touch silicone grain.
#[inline(always)]
fn hash2(ix: i32, iy: i32) -> f32 {
    let mut n = (ix.wrapping_mul(374761393)).wrapping_add(iy.wrapping_mul(668265263));
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((n ^ (n >> 16)) as u32 as f32) * (1.0 / 4294967295.0)
}

#[inline(always)]
fn value_noise2(x: f32, y: f32) -> f32 {
    let fx = x.floor();
    let fy = y.floor();
    let ix = fx as i32;
    let iy = fy as i32;
    let ux = x - fx;
    let uy = y - fy;
    let sx = ux * ux * (3.0 - 2.0 * ux);
    let sy = uy * uy * (3.0 - 2.0 * uy);
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    let ab = a + (b - a) * sx;
    let cd = c + (d - c) * sx;
    ab + (cd - ab) * sy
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
            .join(format!("puck_v2_{body_i}_{size}.rgba"))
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

                        // Subtle soft-touch silicone micro-grain and shadowy surface mottle
                        let fine = value_noise2(p[0] * 64.0 + 13.7, p[1] * 64.0 - 9.2) - 0.5;
                        let mottle = value_noise2(p[0] * 7.5 - 4.1, p[1] * 7.5 + 8.3);
                        let fine_x = value_noise2(p[0] * 64.0 + 14.1, p[1] * 64.0 - 9.2) - 0.5;
                        let fine_y = value_noise2(p[0] * 64.0 + 13.7, p[1] * 64.0 - 8.8) - 0.5;
                        nx += (fine_x - fine) * 0.055;
                        ny += (fine_y - fine) * 0.055;

                        let mut ao = 1.0f32 - (1.0 - mottle) * 0.055 - fine.abs() * 0.032;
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

/// Renders a 3D-lit procedural studio stage (`768x512`) with real depth, key lighting, and cast shadows.
fn build_stage_texture(ctx: &mut Context, shape_idx: usize, bg_idx: usize) -> ImageId {
    let w = 768u32;
    let h = 512u32;
    let bg = BG_COLORS[bg_idx % BG_COLORS.len()];
    let unpack = |hex: u32| -> [f32; 3] {
        [((hex >> 16) & 0xff) as f32, ((hex >> 8) & 0xff) as f32, (hex & 0xff) as f32]
    };
    let top_c = unpack(bg.top);
    let bot_c = unpack(bg.bottom);
    let luma = (top_c[0] * 0.299 + top_c[1] * 0.587 + top_c[2] * 0.114) / 255.0;
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    let inv_w = 1.0 / (w as f32 - 1.0);
    let inv_h = 1.0 / (h as f32 - 1.0);
    let shape = shape_idx % BG_SHAPES.len();

    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let rows_per = (h as usize).div_ceil(threads).max(1);
    let row_bytes = (w as usize) * 4;

    std::thread::scope(|scope| {
        for (chunk_idx, chunk) in rgba.chunks_mut(rows_per * row_bytes).enumerate() {
            let y_start = chunk_idx * rows_per;
            scope.spawn(move || {
                for (local_y, row) in chunk.chunks_exact_mut(row_bytes).enumerate() {
                    let py = y_start + local_y;
                    let v = py as f32 * inv_h;
                    let dy = (v - 0.50) * 1.15;
                    for px in 0..w as usize {
                        let u = px as f32 * inv_w;
                        let dx = (u - 0.5) * 1.5;
                        let dist2 = dx * dx + dy * dy;
                        let spot = (-dist2 * 1.75).exp();
                        let vig = (1.0 - (dist2 * 0.28).min(0.45)).max(0.55);

                        let mut r = bot_c[0] + (top_c[0] - bot_c[0]) * (1.0 - v * 0.78);
                        let mut g = bot_c[1] + (top_c[1] - bot_c[1]) * (1.0 - v * 0.78);
                        let mut b = bot_c[2] + (top_c[2] - bot_c[2]) * (1.0 - v * 0.78);

                        // Overhead key-light pool (stronger on dark stages, gentle highlight on bright stages)
                        let key_boost = (1.0 - luma * 0.55) * 42.0 * spot;
                        r += key_boost;
                        g += key_boost;
                        b += key_boost;

                        match shape {
                            0 => {
                                // Cyc: 3D curved studio cyclorama cove with softbox floor reflection
                                let cove = (-(v - 0.34).powi(2) * 24.0).exp();
                                let curve_shade = (v - 0.34).clamp(-0.34, 0.66);
                                let bounce = if v > 0.34 { 1.0 + 0.14 * spot } else { 0.84 + 0.16 * (1.0 - (0.34 - v) * 1.5).max(0.0) };
                                r = r * bounce + cove * 18.0 * spot + curve_shade * 12.0;
                                g = g * bounce + cove * 18.0 * spot + curve_shade * 12.0;
                                b = b * bounce + cove * 18.0 * spot + curve_shade * 12.0;
                                let grain = (hash2(px as i32, py as i32) - 0.5) * 3.5;
                                r += grain;
                                g += grain;
                                b += grain;
                            }
                            1 => {
                                // Plinth: 3D perspective circular pedestal rising from a deeper studio floor
                                let cx = u - 0.5;
                                let cy_top = (v - 0.48) * 1.48;
                                let cy_bot = (v - 0.545) * 1.48;
                                let r_plinth = 0.34;
                                let d_top = (cx * cx + cy_top * cy_top).sqrt();
                                let d_bot = (cx * cx + cy_bot * cy_bot).sqrt();
                                let sh_d = ((cx - 0.015).powi(2) + (cy_bot - 0.025).powi(2)).sqrt();

                                if d_top <= r_plinth {
                                    // Top face of 3D pedestal with crisp beveled rim
                                    let rim = ((r_plinth - d_top) / 0.018).clamp(0.0, 1.0);
                                    let bevel = (1.0 - rim) * (1.0 - cx * 1.4 - cy_top * 1.2) * 24.0;
                                    r = r * 1.16 + bevel + 12.0 * spot;
                                    g = g * 1.16 + bevel + 12.0 * spot;
                                    b = b * 1.16 + bevel + 12.0 * spot;
                                } else if v > 0.48 && cx.abs() <= r_plinth && d_bot <= r_plinth {
                                    // Vertical cylindrical side wall of pedestal with directional shading
                                    let shade = 0.64 - cx * 0.65;
                                    r *= shade;
                                    g *= shade;
                                    b *= shade;
                                } else {
                                    // Studio floor with cast shadow beneath the pedestal
                                    let cast = if sh_d < r_plinth * 1.18 {
                                        let s = ((sh_d - r_plinth * 0.88) / (r_plinth * 0.30)).clamp(0.0, 1.0);
                                        0.48 + 0.52 * s * s * (3.0 - 2.0 * s)
                                    } else {
                                        1.0
                                    };
                                    r *= 0.78 * cast;
                                    g *= 0.78 * cast;
                                    b *= 0.78 * cast;
                                }
                            }
                            2 => {
                                // Desk: 3D perspective studio tabletop receding to a lit architectural wall
                                let horiz = 0.30;
                                if v < horiz {
                                    let wall_grad = 0.72 + 0.16 * (1.0 - (horiz - v) / horiz);
                                    r *= wall_grad;
                                    g *= wall_grad;
                                    b *= wall_grad;
                                } else {
                                    let depth = (v - horiz) / (1.0 - horiz);
                                    let persp_x = (u - 0.5) / (0.28 + depth * 0.72);
                                    let plank = (persp_x * 6.0).fract();
                                    let seam = (-(plank.min(1.0 - plank) * 42.0).powi(2)).exp();
                                    let grain = (value_noise2(persp_x * 14.0, depth * 5.0) - 0.5) * 14.0;
                                    let lift = 1.08 + depth * 0.10;
                                    r = r * lift + grain * 1.1 - seam * 18.0;
                                    g = g * lift + grain * 0.9 - seam * 18.0;
                                    b = b * lift + grain * 0.7 - seam * 18.0;
                                }
                            }
                            3 => {
                                // Alcove: 3D recessed architectural arch niche with directional side lighting
                                let ax = (u - 0.5) * 1.45;
                                let ay = ((v - 0.44) * 1.15).max(0.0);
                                let arch_d = if v < 0.44 {
                                    (ax * ax + ((v - 0.44) * 1.35).powi(2)).sqrt()
                                } else {
                                    ax.abs()
                                };
                                let niche_r = 0.50;
                                if arch_d < niche_r {
                                    let depth_ao = 0.84 + 0.16 * (1.0 - ((niche_r - arch_d) / 0.16).clamp(0.0, 1.0));
                                    let side_lit = (-ax * 0.14 + ay * 0.05) * 38.0;
                                    r = r * depth_ao + side_lit + 14.0 * spot;
                                    g = g * depth_ao + side_lit + 14.0 * spot;
                                    b = b * depth_ao + side_lit + 14.0 * spot;
                                } else {
                                    let wall_edge = ((arch_d - niche_r) / 0.025).clamp(0.0, 1.0);
                                    let rim = (1.0 - wall_edge) * (1.0 - ax * 1.2) * 26.0;
                                    r = r * 0.76 + rim;
                                    g = g * 0.76 + rim;
                                    b = b * 0.76 + rim;
                                }
                            }
                            _ => {
                                // Slab: 3D beveled travertine studio block with recessed border & mineral pores
                                let bx = (u - 0.5).abs();
                                let by = (v - 0.5).abs();
                                let edge = bx.max(by);
                                let mineral = (value_noise2(u * 22.0, v * 16.0) - 0.5) * 12.0;
                                let pit = if hash2(px as i32 / 2, py as i32 / 2) > 0.965 { -12.0 } else { 0.0 };
                                if edge > 0.42 {
                                    let bevel = ((0.5 - edge) / 0.08).clamp(0.0, 1.0);
                                    let dir_light = if u + v < 1.0 { 1.12 } else { 0.68 };
                                    let k = 0.72 + 0.28 * bevel;
                                    r = r * k * dir_light + mineral;
                                    g = g * k * dir_light + mineral;
                                    b = b * k * dir_light + mineral;
                                } else {
                                    r = r * 1.12 + mineral + pit;
                                    g = g * 1.12 + mineral + pit;
                                    b = b * 1.12 + mineral + pit;
                                }
                            }
                        }

                        let idx = px * 4;
                        row[idx] = (r * vig).clamp(0.0, 255.0) as u8;
                        row[idx + 1] = (g * vig).clamp(0.0, 255.0) as u8;
                        row[idx + 2] = (b * vig).clamp(0.0, 255.0) as u8;
                        row[idx + 3] = 255;
                    }
                }
            });
        }
    });

    ctx.add_image(w, h, rgba)
}

/// Generates a pair of high-res optical textures `(halo_256, core_128)` for bright, foggy, zero-banding LEDs.
fn build_led_textures(ctx: &mut Context) -> (ImageId, ImageId) {
    let make_radial = |size: u32, f: fn(f32) -> f32| -> Vec<u8> {
        let mut rgba = vec![255u8; (size as usize) * (size as usize) * 4];
        let half = (size as f32 - 1.0) * 0.5;
        for y in 0..size {
            for x in 0..size {
                let dx = (x as f32 - half) / half;
                let dy = (y as f32 - half) / half;
                let d = (dx * dx + dy * dy).sqrt();
                let a = if d >= 1.0 {
                    0.0
                } else {
                    let t = ((1.0 - d) / 0.30).clamp(0.0, 1.0);
                    let edge = t * t * (3.0 - 2.0 * t);
                    (f(d) * edge).clamp(0.0, 1.0)
                };
                let idx = ((y as usize) * (size as usize) + (x as usize)) * 4;
                rgba[idx + 3] = (a * 255.0).round() as u8;
            }
        }
        rgba
    };

    let halo_rgba = make_radial(256, |d| {
        let fog = (-d * d * 4.0).exp();
        let scatter = 1.0 / (1.0 + d * d * 10.0);
        (fog * 0.72 + scatter * 0.28).clamp(0.0, 1.0)
    });
    let core_rgba = make_radial(128, |d| {
        let die = (-d * d * 28.0).exp();
        let corona = (-d * d * 7.5).exp();
        (die * 0.65 + corona * 0.35).clamp(0.0, 1.0)
    });

    (ctx.add_image(256, 256, halo_rgba), ctx.add_image(128, 128, core_rgba))
}

/// Draws a bright, foggy subsurface-scattered LED pip whose hue blends smoothly with neighbors.
fn draw_sss_led(ui: &mut Ui, pos: Vec2, r: f32, color: Color, brightness: f32, pulse: f32, led_tex: (ImageId, ImageId)) {
    let b = brightness.clamp(0.0, 1.0);
    if b <= 0.01 {
        return;
    }
    let (halo_tex, core_tex) = led_tex;
    let uv = rect(0., 0., 1., 1.);
    let halo_scale = 11.5 + pulse * 2.8;
    let halo_alpha = (0.92 + pulse * 0.08).min(1.0) * b;
    ui.painter().image(
        Rect::from_center_size(pos, Vec2::splat(r * halo_scale)),
        0.,
        halo_tex,
        uv,
        color.alpha(halo_alpha),
    );
    let mid_col = color.lerp(Color::hex(LED_CORE), 0.32);
    ui.painter().image(
        Rect::from_center_size(pos, Vec2::splat(r * (4.6 + pulse * 0.6))),
        0.,
        core_tex,
        uv,
        mid_col.alpha((0.95 * b).min(1.0)),
    );
    ui.painter().image(
        Rect::from_center_size(pos, Vec2::splat(r * 2.55)),
        0.,
        core_tex,
        uv,
        Color::hex(LED_CORE).alpha((0.98 * b).min(1.0)),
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

        let card_r = if css::spotify() { 12. } else { 24. };
        let max_w = (s.width() - 24.).max(320.);
        let max_h = (s.height() - 24.).max(360.);
        let card_w = (s.width() - 48.).clamp(620.0_f32.min(max_w), 800.0_f32.min(max_w));
        let card_h = (s.height() - 48.).clamp(680.0_f32.min(max_h), 860.0_f32.min(max_h));
        let card = Rect::from_center_size(s.center(), vec2(card_w, card_h));
        let mut ui = Ui::new(ctx, layer, id, card);
        // Match active theme (Spotify dark, Apple Music frosted veil, or Liquid Glass)
        if css::spotify() {
            ui.painter().fill(card, card_r, Color::hex(0x181818));
            ui.painter().stroke(card, card_r, 1., Color::white(0.08));
        } else if css::apple() {
            ui.painter().glass(&Glass::new(card, card_r, Material::blur(56.0)));
            ui.painter().fill(card, card_r, Color::gray(0.11).alpha(0.84));
            ui.painter().stroke(card, card_r, 1., Color::white(0.14));
        } else {
            let mut m = ui.ctx.theme.thick;
            m.blur = m.blur.max(40.0);
            ui.painter().glass(&Glass::new(card, card_r, m));
            ui.painter().fill(card, card_r, Color::gray(0.08).alpha(0.58));
            ui.painter().stroke(card, card_r, 1., Color::white(0.16));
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

        // Header bar with aesthetic Style button + Save Remix + Close
        let head = rect(card.left() + 28., card.top() + 22., card.width() - 56., 38.);
        text(&mut ui, head, "Oxify Stem", 22., Weight::Bold, WHITE);
        let close_r = rect(head.right() - 34., head.top() + 2., 34., 34.);
        let style_btn_r = rect(close_r.left() - 102., head.top() + 3., 92., 32.);
        {
            let st_hit = ui.ctx.interact(id.with("stem-style"), style_btn_r, card, layer, Sense::Click);
            let st_hov = ui.ctx.animate_bool(id.with("stem-style-hov"), st_hit.hovered, Tuning::SNAP).clamp(0., 1.);
            let st_on = self.v.stem_palette_open;
            let fill = if st_on {
                accent_color().alpha(0.22)
            } else {
                Color::white(0.06 + st_hov * 0.06)
            };
            let stroke = if st_on {
                accent_color().alpha(0.70)
            } else {
                Color::white(0.12 + st_hov * 0.14)
            };
            ui.painter().fill(style_btn_r, 16., fill);
            ui.painter().stroke(style_btn_r, 16., 1., stroke);
            let sw_r = rect(style_btn_r.left() + 10., style_btn_r.center().y - 6., 12., 12.);
            let cur_pal = LED_PALETTES[self.extra.stem_led % LED_PALETTES.len()];
            ui.painter().gradient(sw_r, 6., Color::hex(cur_pal.stops[0]), Color::hex(cur_pal.stops[3]), vec2(1., 1.));
            ui.painter().stroke(sw_r, 6., 1., Color::white(0.35));
            let lbl_col = if st_on { WHITE } else { text_color() };
            text(&mut ui, rect(sw_r.right() + 7., style_btn_r.top() + 7., style_btn_r.right() - sw_r.right() - 13., 18.), tr("Style"), 12.5, Weight::Semibold, lbl_col);
            if st_hit.hovered {
                ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
            }
            if st_hit.clicked() {
                self.v.stem_palette_open = !self.v.stem_palette_open;
            }
        }
        let mut action_left = style_btn_r.left();
        if sep_ready {
            if let Some(t) = self.audio.now_playing.as_ref() {
                let save_r = rect(style_btn_r.left() - 124., head.top() + 2., 114., 34.);
                action_left = save_r.left();
                if pill(&mut ui, "stem-save-remix", save_r, tr("Save remix"), Some(Icon::Download), false) {
                    if let Some(sep) = oxify_player::stem::StemShared::global().separated() {
                        let stem_state = self.v.stem.clone();
                        let bass_strength = if self.extra.no_stem_bass_boost {
                            0.0
                        } else {
                            self.extra.stem_bass_boost.unwrap_or(0.6)
                        };
                        let title = format!("{} (Stem Remix)", t.title);
                        let artist_names = t.artist_names.clone();
                        let album = t.album.as_ref().map(|a| a.name.clone()).unwrap_or_default();
                        let fmt = if self.extra.export_format == oxify_core::export_audio::ExportFormat::Ogg {
                            oxify_core::export_audio::ExportFormat::Wav
                        } else {
                            self.extra.export_format
                        };
                        let sr = self.extra.export_sample_rate;
                        let bd = self.extra.export_bit_depth;
                        let br = self.extra.export_bitrate;
                        let dir = self.download_dir();
                        let sanitize = |s: &str| {
                            s.chars()
                                .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
                                .collect::<String>()
                        };
                        let filename = format!("{} - {}.{}", sanitize(&artist_names), sanitize(&title), fmt.extension());
                        let out_path = dir.join(&filename);
                        set_remix_status("Saving remix...", false);
                        std::thread::spawn(move || {
                            let pcm = sep.render_remix(&stem_state, bass_strength);
                            let meta = oxify_core::ogg_tag::ExportMetadata {
                                title,
                                artists: vec![artist_names.clone()],
                                artist_names,
                                album,
                                album_artist: String::new(),
                                track_number: 0,
                                track_total: 0,
                                disc_number: 0,
                                disc_total: 0,
                                date: String::new(),
                                label: String::new(),
                                copyright: String::new(),
                                cover: None,
                            };
                            match oxify_core::export_audio::convert_pcm_for_export(
                                &pcm,
                                sep.sample_rate,
                                2,
                                &meta,
                                fmt,
                                sr,
                                bd,
                                br,
                            ) {
                                Ok(bytes) => {
                                    if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&out_path, &bytes).is_ok() {
                                        set_remix_status(format!("Saved {filename}"), true);
                                    } else {
                                        set_remix_status("Could not write remix file", true);
                                    }
                                }
                                Err(_) => set_remix_status("Remix export failed", true),
                            }
                        });
                    }
                }
            }
        }
        if let Some((status_msg, done)) = current_remix_status() {
            ui.ctx.request_repaint_after(Duration::from_millis(200));
            let title_w = 136.;
            let avail = (action_left - (head.left() + title_w) - 18.).max(0.);
            if avail >= 90. {
                let sw = avail.min(220.);
                let sr = rect(action_left - sw - 10., head.top() + 5., sw, 28.);
                let tint = if done { accent_color() } else { WHITE };
                ui.painter().fill(sr, 14., tint.alpha(0.12));
                ui.painter().stroke(sr, 14., 1., tint.alpha(0.28));
                let l = clamp(&mut ui, &status_msg, 11., Weight::Medium, sr.width() - 18., 1);
                ui.painter().text(vec2(sr.center().x - l.size.x * 0.5, sr.center().y - l.size.y * 0.5), &l, tint);
            }
        }
        let outside = bg.clicked() && ui.ctx.input.pointer.is_some_and(|p| !card.contains(p));
        if ui.ctx.input.take_key(Key::Escape) {
            if self.v.stem_palette_open {
                self.v.stem_palette_open = false;
            } else {
                self.v.stem_open = false;
                self.v.stem_groove_drag = None;
                return;
            }
        }
        if icon(&mut ui, "stem-close", close_r, Icon::Close, tr("Close"), false) || outside {
            self.v.stem_open = false;
            self.v.stem_palette_open = false;
            self.v.stem_groove_drag = None;
            return;
        }

        // Keyboard shortcuts when Stem modal is open
        if self.audio.now_playing.is_some() {
            if ui.ctx.input.take_key(Key::Space) {
                self.toggle();
            }
            if ui.ctx.input.take_key(Key::Left) {
                self.player.seek_ms(self.audio.position_ms.saturating_sub(5000));
            }
            if ui.ctx.input.take_key(Key::Right) {
                let dur = self.audio.duration_ms.max(1);
                self.player.seek_ms((self.audio.position_ms + 5000).min(dur));
            }
            if ui.ctx.input.take_key(Key::Char('r')) {
                self.v.stem.reverse = !self.v.stem.reverse;
            }
            if ui.ctx.input.take_key(Key::Char('l')) {
                self.v.stem.loop_state.active = !self.v.stem.loop_state.active;
                if self.v.stem.loop_state.active {
                    let dur = self.audio.duration_ms.max(1000);
                    let len = if self.v.stem.loop_state.end_ms > self.v.stem.loop_state.start_ms {
                        (self.v.stem.loop_state.end_ms - self.v.stem.loop_state.start_ms).clamp(1000, 16_000)
                    } else {
                        4000
                    };
                    let start = self.audio.position_ms.min(dur.saturating_sub(len));
                    self.v.stem.loop_state.start_ms = start;
                    self.v.stem.loop_state.end_ms = (start + len).min(dur);
                }
            }
            if sep_ready {
                for (ch_key, kind) in [
                    ('1', StemKind::Vocals),
                    ('2', StemKind::Drums),
                    ('3', StemKind::Bass),
                    ('4', StemKind::Other),
                ] {
                    if ui.ctx.input.take_key(Key::Char(ch_key)) {
                        self.v.stem.toggle_mute(kind);
                    }
                }
            }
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

        let mut body_top = sub_r.bottom() + 14.;
        if sep_active {
            let pbox = rect(head.left(), body_top, head.width(), 38.);
            ui.painter().fill(pbox, 10., Color::white(0.05));
            let label = if sep_pct > 0 {
                format!("{sep_phase}  {sep_pct}%")
            } else {
                sep_phase.clone()
            };
            text(&mut ui, rect(pbox.left() + 14., pbox.top() + 5., pbox.width() - 28., 16.), &label, 12., Weight::Semibold, WHITE);
            let bar_r = rect(pbox.left() + 14., pbox.top() + 25., pbox.width() - 28., 5.);
            ui.painter().fill(bar_r, 2.5, Color::white(0.14));
            let frac = if sep_pct > 0 {
                (sep_pct as f32 / 100.0).clamp(0.04, 1.0)
            } else {
                0.15
            };
            ui.painter().fill(rect(bar_r.left(), bar_r.top(), bar_r.width() * frac, bar_r.height()), 2.5, accent_color());
            body_top = pbox.bottom() + 12.;
        } else if !any_model {
            let banner = rect(head.left(), body_top, head.width(), 28.);
            ui.painter().fill(banner, 8., Color::hex(0xffb84d).alpha(0.12));
            text(
                &mut ui,
                rect(banner.left() + 12., banner.top() + 4., banner.width() - 24., 20.),
                "Tip: Download a neural model in Settings → Oxify Stem for full AI stem separation.",
                11.5,
                Weight::Medium,
                Color::hex(0xffb84d),
            );
            body_top = banner.bottom() + 12.;
        }

        let content_x = card.left() + 28.;
        let content_w = card.width() - 56.;
        let has_track = self.audio.now_playing.is_some();

        // 1-Tap Mood Presets (clean 2x5 grid)
        let mood_h = 64.;
        let mood_card = rect(content_x, body_top, content_w, mood_h);
        {
            let prev_en = ui.enabled;
            let prev_op = ui.opacity;
            let cols = 5usize;
            let c_gap = 8.;
            let r_gap = 6.;
            let mw = (mood_card.width() - c_gap * (cols as f32 - 1.)) / cols as f32;
            let mh = 28.;
            for (i, preset) in StemPreset::ALL.iter().enumerate() {
                let col_i = i % cols;
                let row_i = i / cols;
                let needs_stems = matches!(preset, StemPreset::Karaoke | StemPreset::Acapella | StemPreset::BassHead | StemPreset::Club);
                let allowed = has_track && (!needs_stems || sep_ready);
                ui.enabled = prev_en && allowed;
                ui.opacity = if allowed { prev_op } else { prev_op * 0.40 };
                let r = rect(mood_card.left() + col_i as f32 * (mw + c_gap), mood_card.top() + row_i as f32 * (mh + r_gap), mw, mh);
                let active = allowed && preset.is_active(&self.v.stem);
                if pill(&mut ui, ("stem-mood", i), r, preset.label(), None, active) && allowed {
                    preset.apply(&mut self.v.stem);
                }
                if !allowed && has_track && needs_stems && ui.ctx.input.pointer.is_some_and(|p| r.contains(p)) {
                    tooltip(ui.ctx, id.with(("stem-mood-tip", i)), r, tr("Separate stems first for clean vocal/bass isolation"));
                }
            }
            ui.enabled = prev_en;
            ui.opacity = prev_op;
        }
        let stage_top = mood_card.bottom() + 12.;

        // Bottom stack layout (measured bottom-up so spacing stays even at every window size)
        let row2_h = 38.;
        let row1_h = 32.;
        let wave_h = 42.;
        let row2 = rect(content_x, card.bottom() - 22. - row2_h, content_w, row2_h);
        let row1 = rect(content_x, row2.top() - 12. - row1_h, content_w, row1_h);
        let wave_r = rect(content_x, row1.top() - 12. - wave_h, content_w, wave_h);
        let stage_bottom = wave_r.top() - 12.;

        // 3D Lenticular Pebble Stage
        let stage = rect(content_x, stage_top, content_w, (stage_bottom - stage_top).max(160.));
        let cta_reserve = if !sep_ready && !sep_active { 52. } else { 0. };
        let puck_area = rect(stage.left(), stage.top(), stage.width(), (stage.height() - cta_reserve).max(140.));
        let center_pt = puck_area.center();
        let puck_r = (puck_area.width().min(puck_area.height() - 78.) * 0.44).clamp(108., 204.);

        let bg_idx = self.extra.stem_bg_color % BG_COLORS.len();
        let shape_idx = self.extra.stem_bg_shape % BG_SHAPES.len();
        let bg_c = BG_COLORS[bg_idx];
        let light_stage = (((bg_c.top >> 16) & 0xff) * 3 + ((bg_c.top >> 8) & 0xff) * 6 + (bg_c.top & 0xff)) > 1500;
        let accent = if bg_idx == 0 {
            accent_color()
        } else {
            Color::hex(bg_c.accent)
        };
        let stage_tex = match self.v.stem_stage_tex {
            Some((k, id)) if k == (shape_idx, bg_idx) => id,
            old => {
                if let Some((_, old_id)) = old {
                    ui.ctx.remove_image(old_id);
                }
                let id = build_stage_texture(ui.ctx, shape_idx, bg_idx);
                self.v.stem_stage_tex = Some(((shape_idx, bg_idx), id));
                id
            }
        };
        let live_meters = oxify_player::stem::StemShared::global().stem_meters();
        let avg_energy = if sep_ready && self.audio.is_playing() {
            (live_meters.iter().sum::<f32>() * 0.25).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let palette = LED_PALETTES[self.extra.stem_led % LED_PALETTES.len()];
        let stage_glow = if self.v.stem.solo.is_some() {
            Color::hex(0x38a8ff)
        } else if sep_ready {
            Color::hex(palette.stops[0]).lerp(accent, 0.30)
        } else {
            accent
        };
        let led_tex = *self.v.stem_led_tex.get_or_insert_with(|| build_led_textures(ui.ctx));
        ui.in_rect("stem-bg-shape", stage, |ui| {
            ui.clip = ui.clip.intersect(stage);
            ui.painter().image(stage, 18., stage_tex, rect(0., 0., 1., 1.), Color::WHITE);
            if sep_ready && avg_energy > 0.01 {
                let bounce_r = puck_r * (2.5 + avg_energy * 0.45);
                ui.painter().image(
                    Rect::from_center_size(center_pt, Vec2::splat(bounce_r)),
                    0.,
                    led_tex.0,
                    rect(0., 0., 1., 1.),
                    stage_glow.alpha(0.14 + avg_energy * 0.16),
                );
            }
            ui.painter().stroke(stage, 18., 1., Color::white(0.08));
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

        // Dynamic GPU drop shadow (crisp contact shadow + soft ambient shadow for strong 3D lift)
        let contact_shift = vec2(self.v.stem_tilt.y * -10., 8. + self.v.stem_tilt.x * 8.);
        let contact_rect = Rect::from_center_size(
            center_pt + contact_shift,
            vec2(puck_r * 1.94 * self.v.stem_tilt.y.cos().max(0.75), puck_r * 1.94 * self.v.stem_tilt.x.cos().max(0.75)),
        );
        ui.painter().shadow(contact_rect, puck_r, 14., Color::BLACK.alpha(0.72));

        let shadow_shift = vec2(self.v.stem_tilt.y * -28., 22. + self.v.stem_tilt.x * 22.);
        let shadow_rect = Rect::from_center_size(
            center_pt + shadow_shift,
            vec2(puck_r * 2.02 * self.v.stem_tilt.y.cos().max(0.75), puck_r * 2.02 * self.v.stem_tilt.x.cos().max(0.75)),
        );
        ui.painter().shadow(shadow_rect, puck_r, 42., Color::BLACK.alpha(0.68));

        let tex_rect = Rect::from_center_size(center_pt, Vec2::splat(puck_r * 2.20));
        ui.painter().image(tex_rect, 0., tex, rect(0., 0., 1., 1.), Color::WHITE);

        // Four radial touch-sensitive grooves: restricted/dimmed until stems are separated
        if sep_ready && self.audio.is_playing() {
            ui.ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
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

            // 4 bright, foggy subsurface-scattered LED pips per groove (recessed socket when unlit/locked)
            let gain = if sep_ready { self.v.stem.effective_gain(kind) } else { 0.0 };
            let segments = 4usize;
            let exact = gain * segments as f32;
            let pip_r = (puck_r * 0.044).clamp(5.4, 8.6);
            let pulse = if sep_ready && self.audio.is_playing() { live_meters[idx] } else { 0.0 };
            let mut prev: Option<(Vec2, Color, f32)> = None;
            for seg in 0..segments {
                let t = (seg as f32 + 0.5) / segments as f32;
                let rad = 0.36 + t * (0.81 - 0.36);
                let z = Z_RAD * (1.0 - rad * rad).max(0.0).sqrt() * 0.88;
                let pos = project_3d([dir[0] * rad, dir[1] * rad, z], self.v.stem_tilt, center_pt, puck_r);

                if !sep_ready {
                    ui.painter().fill(
                        Rect::from_center_size(pos, Vec2::splat(pip_r * 1.45)),
                        pip_r * 0.725,
                        Color::black(0.24),
                    );
                    ui.painter().fill(
                        Rect::from_center_size(pos, Vec2::splat(pip_r * 0.9)),
                        pip_r * 0.45,
                        Color::white(0.08),
                    );
                    continue;
                }

                let lit = (exact - seg as f32).clamp(0.0, 1.0);
                let brightness = lit * lit * (3.0 - 2.0 * lit);
                if brightness < 0.02 {
                    ui.painter().fill(
                        Rect::from_center_size(pos, Vec2::splat(pip_r * 1.35)),
                        pip_r * 0.675,
                        Color::black(0.22),
                    );
                    prev = None;
                    continue;
                }

                let c = if self.v.stem.solo == Some(kind) {
                    Color::hex(0x38a8ff)
                } else {
                    Color::hex(palette.stops[seg])
                };
                if let Some((pp, pc, pb)) = prev {
                    let mid = pp.lerp(pos, 0.5);
                    let mc = pc.lerp(c, 0.5);
                    let mb = pb.min(brightness);
                    ui.painter().image(
                        Rect::from_center_size(mid, Vec2::splat(pip_r * 8.6)),
                        0.,
                        led_tex.0,
                        rect(0., 0., 1., 1.),
                        mc.alpha(0.48 * mb),
                    );
                }
                draw_sss_led(&mut ui, pos, pip_r, c, brightness, pulse, led_tex);
                prev = Some((pos, c, brightness));
            }
        }

        // Central concave button dish (smaller, 0.25R diameter, clean gap from grooves)
        let play_pt = project_3d([0., 0., Z_RAD * 0.94], self.v.stem_tilt, center_pt, puck_r);
        let dish_d = puck_r * 0.25;
        let play_r = Rect::from_center_size(play_pt, Vec2::splat(dish_d));
        let play_hit = ui.ctx.interact(id.with("stem-play"), play_r, stage, layer, Sense::Click);
        let play_hover = ui.ctx.animate_bool(id.with("stem-play-hov"), play_hit.hovered, Tuning::SNAP).clamp(0., 1.);
        if play_hit.hovered {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
            tooltip(ui.ctx, play_hit.id, play_r, tr("Play / Pause"));
        }
        if play_hit.clicked() {
            self.toggle();
        }
        if has_track {
            let glyph_icon = if self.audio.is_playing() { Icon::Pause } else { Icon::Play };
            let glyph_sz = (dish_d * (0.40 + play_hover * 0.06)).clamp(11., 20.);
            let glyph_alpha = 0.52 + play_hover * 0.38;
            ui.painter().icon(play_pt, glyph_sz, glyph_icon, WHITE.alpha(glyph_alpha));
        }

        // Floating percentage callout when dragging a stem groove
        if let Some((drag_idx, dist)) = self.v.stem_groove_drag {
            if dist > 3.0 {
                if let Some((kind, dir)) = dirs.get(drag_idx).copied() {
                    let gain = self.v.stem.effective_gain(kind);
                    let tip_pos = project_3d([dir[0] * 0.62, dir[1] * 0.62, Z_RAD * 0.92], self.v.stem_tilt, center_pt, puck_r) + vec2(0., -24.);
                    let label = format!("{} {:.0}%", kind.label(), gain * 100.);
                    let l = clamp(&mut ui, &label, 11.5, Weight::Semibold, 120., 1);
                    let box_r = Rect::from_center_size(tip_pos, vec2(l.size.x + 18., 24.));
                    ui.painter().shadow(box_r, 12., 10., Color::BLACK.alpha(0.45));
                    ui.painter().fill(box_r, 12., Color::hex(0x141416).alpha(0.92));
                    ui.painter().stroke(box_r, 12., 1., accent.alpha(0.55));
                    ui.painter().text(vec2(box_r.center().x - l.size.x * 0.5, box_r.center().y - l.size.y * 0.5), &l, WHITE);
                }
            }
        }

        // 4 purposeful stem mixer badges around the puck (click label to mute, click S to solo, live meter bar)
        for (kind, offset) in [
            (StemKind::Vocals, vec2(0., -(puck_r + 22.))),
            (StemKind::Drums, vec2(puck_r + 66., 0.)),
            (StemKind::Bass, vec2(0., puck_r + 22.)),
            (StemKind::Other, vec2(-(puck_r + 66.), 0.)),
        ] {
            let idx = kind as usize;
            let badge_w = 108.;
            let badge_h = 30.;
            let pad = 4.;
            let raw_center = center_pt + offset;
            let clamped_center = vec2(
                raw_center.x.clamp(stage.left() + badge_w * 0.5 + pad, (stage.right() - badge_w * 0.5 - pad).max(stage.left() + badge_w * 0.5 + pad)),
                raw_center.y.clamp(stage.top() + badge_h * 0.5 + pad, (stage.bottom() - badge_h * 0.5 - pad).max(stage.top() + badge_h * 0.5 + pad)),
            );
            let badge_r = Rect::from_center_size(clamped_center, vec2(badge_w, badge_h));
            if !stage.contains(badge_r.min) || !stage.contains(badge_r.max) {
                continue;
            }
            let gain = if sep_ready { self.v.stem.effective_gain(kind) } else { 1.0 };
            let muted = sep_ready && gain < 0.01;
            let soloed = sep_ready && self.v.stem.solo == Some(kind);
            let solo_t = ui.ctx.animate_bool(id.with(("stem-solo-anim", idx)), soloed, Tuning::SNAP).clamp(0., 1.);
            let mute_t = ui.ctx.animate_bool(id.with(("stem-mute-anim", idx)), muted, Tuning::SNAP).clamp(0., 1.);

            let bg_col = if soloed {
                Color::hex(0x38a8ff).alpha(if light_stage { 0.24 } else { 0.16 })
            } else if light_stage {
                Color::black(if muted { 0.08 } else { 0.18 })
            } else if muted {
                Color::white(0.03)
            } else {
                Color::white(0.06)
            };
            let base_border = if light_stage { Color::black(0.16) } else { Color::white(0.10) };
            let border_col = base_border.lerp(Color::hex(0x38a8ff).alpha(0.70), solo_t);
            ui.painter().fill(badge_r, 10., bg_col);
            ui.painter().stroke(badge_r, 10., 1., border_col);

            let solo_btn_r = rect(badge_r.right() - 24., badge_r.top() + 4., 20., 22.);
            let lbl_hit_r = rect(badge_r.left(), badge_r.top(), badge_r.width() - if sep_ready { 26. } else { 0. }, badge_r.height());
            let hit_r = ui.ctx.interact(id.with(("stem-lbl", idx)), lbl_hit_r, stage, layer, Sense::Click);
            if hit_r.hovered && sep_ready {
                ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                let hint = if muted { tr("Click to unmute") } else { tr("Click to mute") };
                tooltip(ui.ctx, hit_r.id, badge_r, &format!("{}: {:.0}% · {hint}", kind.label(), gain * 100.));
            }
            if hit_r.clicked() && sep_ready {
                self.v.stem.toggle_mute(kind);
            }

            let col = if soloed {
                if light_stage { Color::hex(0x0b63ce) } else { Color::hex(0x38a8ff) }
            } else {
                let base_txt = if light_stage { Color::hex(0x161618) } else { text_color() };
                base_txt.alpha(1.0 - mute_t * 0.58)
            };
            let status_txt = if !sep_ready {
                kind.label().to_string()
            } else if muted {
                format!("{} · M", kind.label())
            } else {
                format!("{} {:.0}%", kind.label(), gain * 100.)
            };
            let text_r = rect(badge_r.left() + 8., badge_r.top() + 3., lbl_hit_r.width() - 10., 20.);
            let l = clamp(&mut ui, &status_txt, 11., Weight::Semibold, text_r.width(), 1);
            ui.painter().text(vec2(text_r.left(), text_r.center().y - l.size.y * 0.5), &l, col);

            if sep_ready {
                let s_hit = ui.ctx.interact(id.with(("stem-solo-btn", idx)), solo_btn_r, stage, layer, Sense::Click);
                if s_hit.hovered {
                    ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                    tooltip(ui.ctx, s_hit.id, solo_btn_r, if soloed { tr("Unsolo stem") } else { tr("Solo stem") });
                }
                if s_hit.clicked() {
                    self.v.stem.toggle_solo(kind);
                }
                ui.painter().fill(
                    solo_btn_r,
                    6.,
                    if soloed { Color::hex(0x38a8ff) } else if s_hit.hovered { Color::white(0.14) } else { Color::white(0.07) },
                );
                center(&mut ui, solo_btn_r, "S", 10., Weight::Bold, if soloed { WHITE } else { muted_color() });

                // Tiny live meter bar along the bottom edge of the badge
                let meter = if self.audio.is_playing() && !muted { live_meters[idx].clamp(0.0, 1.0) } else { 0.0 };
                let bar_w = badge_r.width() - 16.;
                let bar_r = rect(badge_r.left() + 8., badge_r.bottom() - 4.5, bar_w, 2.2);
                ui.painter().fill(bar_r, 1.1, Color::white(0.08));
                if meter > 0.01 {
                    let m_col = if soloed { Color::hex(0x38a8ff) } else { Color::hex(palette.stops[0]) };
                    ui.painter().fill(rect(bar_r.left(), bar_r.top(), bar_r.width() * meter, bar_r.height()), 1.1, m_col);
                }
            }
        }

        // Clear inline CTA when stems are not yet separated
        if !sep_ready && !sep_active {
            let cta_w = 248.;
            let cta_r = rect(center_pt.x - cta_w * 0.5, stage.bottom() - 42., cta_w, 32.);
            if !has_track {
                ui.painter().fill(cta_r, 15., Color::white(0.05));
                center(&mut ui, cta_r, tr("Play a track to mix stems"), 11.5, Weight::Medium, muted_color());
            } else if model_installed {
                if pill(&mut ui, "stem-stage-sep", cta_r, tr("Separate stems for mixing"), Some(Icon::Stem), true) {
                    if let Some(t) = self.audio.now_playing.as_ref() {
                        self.v.stem_sep_requested = Some((t.uri.clone(), self.extra.stem_model));
                        self.player.send(PlayerCommand::SeparateStems {
                            data_dir: data_dir.clone(),
                            model_idx: self.extra.stem_model,
                        });
                    }
                }
            } else if pill(&mut ui, "stem-stage-settings", cta_r, tr("Download AI model in Settings"), Some(Icon::Download), false) {
                self.v.stem_open = false;
                self.v.stem_palette_open = false;
                self.v.stem_groove_drag = None;
                self.go(Route::Settings);
                return;
            }
        }

        // Glowing Song Bar: visual waveform + clickable seek + highlighted Loop region + timestamps
        let shared = oxify_player::stem::StemShared::global();
        let dur_ms = self.audio.duration_ms.max(1);
        let pos_ms = self.audio.position_ms.min(dur_ms);
        let progress = (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0);
        if let Some(t) = self.audio.now_playing.as_ref() {
            let needs_peaks = self.v.stem_wave.as_ref().is_none_or(|(uri, _)| uri != &t.uri);
            if needs_peaks && sep_ready {
                if let Some(sep) = shared.separated() {
                    if sep.track_uri == t.uri {
                        self.v.stem_wave = Some((t.uri.clone(), sep.overview_peaks(80)));
                    }
                }
            }
        }
        let wave_r_rad = if css::spotify() { 8. } else { 12. };
        let wave_fill = if css::spotify() { Color::hex(0x242424) } else { Color::white(0.045) };
        ui.painter().fill(wave_r, wave_r_rad, wave_fill);
        ui.painter().stroke(wave_r, wave_r_rad, 1., Color::white(0.07));
        let time_w = 38.;
        let inner = rect(wave_r.left() + 10. + time_w, wave_r.top() + 8., (wave_r.width() - 20. - time_w * 2.).max(60.), wave_r.height() - 16.);
        center(&mut ui, rect(wave_r.left() + 6., wave_r.top(), time_w, wave_r.height()), &format_ms(pos_ms), 11., Weight::Medium, muted_color());
        center(&mut ui, rect(wave_r.right() - 6. - time_w, wave_r.top(), time_w, wave_r.height()), &format_ms(dur_ms), 11., Weight::Medium, muted_color());
        if self.v.stem.loop_state.active && self.v.stem.loop_state.end_ms > self.v.stem.loop_state.start_ms {
            let ls = (self.v.stem.loop_state.start_ms as f32 / dur_ms as f32).clamp(0.0, 1.0);
            let le = (self.v.stem.loop_state.end_ms as f32 / dur_ms as f32).clamp(ls, 1.0);
            let lr = rect(inner.left() + ls * inner.width(), wave_r.top() + 4., ((le - ls) * inner.width()).max(4.), wave_r.height() - 8.);
            ui.painter().fill(lr, 6., accent.alpha(0.24));
            ui.painter().stroke(lr, 6., 1.2, accent.alpha(0.85));

            // Draggable loop start/end handles
            let handle_w = 10.;
            let hs_r = Rect::from_center_size(vec2(lr.left(), lr.center().y), vec2(handle_w, lr.height()));
            let he_r = Rect::from_center_size(vec2(lr.right(), lr.center().y), vec2(handle_w, lr.height()));
            let hs = ui.ctx.interact(id.with("stem-loop-start"), hs_r, wave_r, layer, Sense::Drag);
            let he = ui.ctx.interact(id.with("stem-loop-end"), he_r, wave_r, layer, Sense::Drag);
            if hs.hovered || he.hovered || hs.held || he.held {
                ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
            }
            if hs.held {
                if let Some(ptr) = hs.pointer {
                    let frac = ((ptr.x - inner.left()) / inner.width().max(1.)).clamp(0.0, 1.0);
                    let ms = (frac * dur_ms as f32).round() as u64;
                    self.v.stem.loop_state.start_ms = ms.min(self.v.stem.loop_state.end_ms.saturating_sub(1000));
                }
            }
            if he.held {
                if let Some(ptr) = he.pointer {
                    let frac = ((ptr.x - inner.left()) / inner.width().max(1.)).clamp(0.0, 1.0);
                    let ms = (frac * dur_ms as f32).round() as u64;
                    self.v.stem.loop_state.end_ms = ms.max(self.v.stem.loop_state.start_ms.saturating_add(1000)).min(dur_ms);
                }
            }
            for (hr, active_h) in [(hs_r, hs.hovered || hs.held), (he_r, he.hovered || he.held)] {
                let pill_h = rect(hr.center().x - 1.5, hr.top() + 4., 3., hr.height() - 8.);
                ui.painter().fill(pill_h, 1.5, if active_h { WHITE } else { accent });
            }
        }
        let bars = 80usize;
        let step = inner.width() / bars as f32;
        let bw = (step * 0.58).max(1.5);
        let cur_uri = self.audio.now_playing.as_ref().map(|t| t.uri.as_str());
        for i in 0..bars {
            let frac = (i as f32 + 0.5) / bars as f32;
            let amp = self
                .v
                .stem_wave
                .as_ref()
                .filter(|(uri, _)| cur_uri == Some(uri.as_str()))
                .and_then(|(_, p)| p.get(i).copied())
                .unwrap_or(0.32);
            let bh = (inner.height() * amp).max(3.);
            let bx = inner.left() + i as f32 * step + (step - bw) * 0.5;
            let by = inner.center().y - bh * 0.5;
            let c = if frac <= progress { accent } else { Color::white(0.22) };
            ui.painter().fill(rect(bx, by, bw, bh), bw * 0.5, c);
        }
        if has_track {
            let playhead_x = inner.left() + progress * inner.width();
            ui.painter().line(
                vec2(playhead_x, wave_r.top() + 5.),
                vec2(playhead_x, wave_r.bottom() - 5.),
                1.5,
                WHITE.alpha(0.85),
            );
        }
        let wave_hit = ui.ctx.interact(id.with("stem-wave"), inner.expand2(vec2(4., 8.)), wave_r, layer, Sense::Drag);
        if wave_hit.hovered && self.audio.now_playing.is_some() {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
            if let Some(ptr) = wave_hit.pointer {
                let frac = ((ptr.x - inner.left()) / inner.width().max(1.)).clamp(0.0, 1.0);
                let hover_ms = (frac * dur_ms as f32).round() as u64;
                ui.painter().line(
                    vec2(inner.left() + frac * inner.width(), wave_r.top() + 6.),
                    vec2(inner.left() + frac * inner.width(), wave_r.bottom() - 6.),
                    1.,
                    WHITE.alpha(0.32),
                );
                tooltip(ui.ctx, wave_hit.id, wave_r, &format!("{} · {}", format_ms(hover_ms), tr("Click or drag to jump")));
            } else {
                tooltip(ui.ctx, wave_hit.id, wave_r, tr("Click or drag to jump"));
            }
        }
        if (wave_hit.clicked() || wave_hit.held) && self.audio.now_playing.is_some() {
            if let Some(ptr) = wave_hit.pointer {
                let frac = ((ptr.x - inner.left()) / inner.width().max(1.)).clamp(0.0, 1.0);
                let target_ms = (frac * dur_ms as f32).round() as u64;
                self.player.seek_ms(target_ms);
            }
        }

        // Row 1: Master Volume (left) + Bass Boost locked behind stem separation (right)
        let row1_split = (row1.width() * 0.44).clamp(180., 280.);
        self.volume(&mut ui, rect(row1.left(), row1.top(), row1_split, row1.height()));

        let bass_x = row1.left() + row1_split + 18.;
        let bass_area = rect(bass_x, row1.top(), (row1.right() - bass_x).max(120.), row1.height());
        let mut on = sep_ready && !self.extra.no_stem_bass_boost;
        let mut strength = self.extra.stem_bass_boost.unwrap_or(0.6);
        let toggle_r = rect(bass_x, row1.top() + 1., 108., 30.);
        let label = if !sep_ready {
            "Bass: Locked"
        } else if on {
            "Bass: On"
        } else {
            "Bass: Off"
        };
        let mut changed = false;
        let prev_en = ui.enabled;
        let prev_op = ui.opacity;
        ui.enabled = prev_en && sep_ready;
        if !sep_ready {
            ui.opacity = prev_op * 0.40;
        }
        if pill(&mut ui, "stem-bass-boost", toggle_r, label, None, on) && sep_ready {
            on = !on;
            changed = true;
        }
        let bass_pct_r = rect(row1.right() - 40., row1.top() + 4., 40., 24.);
        let bass_pct_txt = if !sep_ready {
            "—".to_string()
        } else if on {
            format!("{:.0}%", strength * 100.)
        } else {
            "Off".to_string()
        };
        text(&mut ui, bass_pct_r, &bass_pct_txt, 11.5, Weight::Semibold, if on { accent } else { muted_color().alpha(0.55) });
        let slider_r = rect(toggle_r.right() + 10., row1.top() + 5., (bass_pct_r.left() - toggle_r.right() - 18.).max(50.), 22.);
        let slid = {
            let b_en = ui.enabled;
            let b_op = ui.opacity;
            ui.enabled = b_en && on;
            if sep_ready && !on {
                ui.opacity = b_op * 0.45;
            }
            let r = ui.in_rect("stem-bass-strength", slider_r, |ui| {
                ui.add(Slider::new(&mut strength, 0.0..=1.0).scale(0.55).width(slider_r.width()).tint(accent).track_color(Color::white(0.18)))
            });
            ui.enabled = b_en;
            ui.opacity = b_op;
            r
        };
        ui.enabled = prev_en;
        ui.opacity = prev_op;
        if !sep_ready && ui.ctx.input.pointer.is_some_and(|p| bass_area.contains(p)) {
            tooltip(ui.ctx, id.with("stem-bass-locked-tip"), bass_area, tr("Separate stems first"));
        } else {
            let bass_tip_hit = ui.ctx.interact(id.with("stem-bass-tip"), bass_pct_r, row1, layer, Sense::Hover);
            if bass_tip_hit.hovered {
                tooltip(
                    ui.ctx,
                    bass_tip_hit.id,
                    bass_pct_r,
                    "Don't worry if the bass sounds quiet — many songs have very little bass. Try Queen's \"Another One Bites the Dust\" to hear it clearly!",
                );
            }
        }
        ui.ctx.access_label(slid.id, "Bass boost strength");
        if sep_ready {
            changed |= slid.changed();
            if changed {
                self.extra.no_stem_bass_boost = !on;
                self.extra.stem_bass_boost = Some(strength);
                shared.set_bass_boost(if on { strength } else { 0.0 });
            }
            if slid.released || (changed && !slid.held) {
                self.save();
            }
        }

        // Row 2: Playful controls (work on any playing track without AI stem separation)
        let prev_en = ui.enabled;
        let prev_op = ui.opacity;
        ui.enabled = prev_en && has_track;
        if !has_track {
            ui.opacity = prev_op * 0.38;
        }

        let gap = 8.;
        let rev_w = 78.;
        let loop_w = 64.;
        let len_w = 40.;
        let fx_btn_w = 104.;
        let reset_w = 64.;
        let fixed_w = rev_w + loop_w + len_w + fx_btn_w + reset_w + gap * 6.;
        let flex_w = (row2.width() - fixed_w).max(120.);
        let fx_slid_w = (flex_w * 0.45).max(50.);
        let spd_area_w = (flex_w - fx_slid_w).max(70.);

        let mut cx = row2.left();
        if pill(&mut ui, "stem-rev", rect(cx, row2.top(), rev_w, 38.), tr("Reverse"), None, self.v.stem.reverse) && has_track {
            self.v.stem.reverse = !self.v.stem.reverse;
        }
        cx += rev_w + gap;

        let cur_loop_ms = if self.v.stem.loop_state.end_ms > self.v.stem.loop_state.start_ms {
            self.v.stem.loop_state.end_ms - self.v.stem.loop_state.start_ms
        } else {
            4000
        };
        if pill(&mut ui, "stem-loop", rect(cx, row2.top(), loop_w, 38.), tr("Loop"), None, self.v.stem.loop_state.active) && has_track {
            self.v.stem.loop_state.active = !self.v.stem.loop_state.active;
            if self.v.stem.loop_state.active {
                let len = cur_loop_ms.clamp(1000, 16_000);
                if dur_ms > len {
                    let start = pos_ms.min(dur_ms - len);
                    self.v.stem.loop_state.start_ms = start;
                    self.v.stem.loop_state.end_ms = start + len;
                } else {
                    self.v.stem.loop_state.start_ms = 0;
                    self.v.stem.loop_state.end_ms = dur_ms.max(1000);
                }
            }
        }
        cx += loop_w + 4.;

        let loop_len_lbl = format!("{}s", (cur_loop_ms / 1000).max(1));
        if pill(&mut ui, "stem-loop-len", rect(cx, row2.top(), len_w, 38.), &loop_len_lbl, None, self.v.stem.loop_state.active) && has_track {
            let next_ms = match cur_loop_ms {
                0..=2500 => 4000,
                2501..=5000 => 8000,
                _ => 2000,
            };
            let start = if self.v.stem.loop_state.active {
                self.v.stem.loop_state.start_ms.min(dur_ms.saturating_sub(next_ms))
            } else {
                pos_ms.min(dur_ms.saturating_sub(next_ms))
            };
            self.v.stem.loop_state.start_ms = start;
            self.v.stem.loop_state.end_ms = (start + next_ms).min(dur_ms.max(1000));
        }
        cx += len_w + gap;

        let fx_active = self.v.stem.fx != StemFx::None;
        let fx_lbl = if !fx_active {
            "Effect: Off".to_string()
        } else {
            format!("{} {:.0}%", self.v.stem.fx.label(), self.v.stem.fx_amount * 100.)
        };
        if pill(&mut ui, "stem-fx", rect(cx, row2.top(), fx_btn_w, 38.), &fx_lbl, None, fx_active) && has_track {
            self.v.stem.fx = self.v.stem.fx.next();
        }
        cx += fx_btn_w + 6.;

        let fx_slid_r = rect(cx, row2.top() + 8., fx_slid_w, 22.);
        let mut fx_amt = self.v.stem.fx_amount;
        let fx_slid = {
            let p_en = ui.enabled;
            let p_op = ui.opacity;
            ui.enabled = p_en && fx_active;
            if !fx_active {
                ui.opacity = p_op * 0.38;
            }
            let r = ui.in_rect("stem-fx-slider", fx_slid_r, |ui| {
                ui.add(Slider::new(&mut fx_amt, 0.0..=1.0).scale(0.55).width(fx_slid_r.width()).tint(accent).track_color(Color::white(0.18)))
            });
            ui.enabled = p_en;
            ui.opacity = p_op;
            r
        };
        ui.ctx.access_label(fx_slid.id, "Effect strength");
        if fx_slid.changed() && has_track && fx_active {
            self.v.stem.fx_amount = fx_amt;
        }
        cx += fx_slid_w + gap;

        // Speed: clickable readout (resets to 1.00x) + smooth slider
        let spd_lbl_r = rect(cx, row2.top() + 8., 40., 22.);
        let spd_hit = ui.ctx.interact(id.with("stem-speed-reset"), spd_lbl_r, row2, layer, Sense::Click);
        if spd_hit.hovered && has_track {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
            tooltip(ui.ctx, spd_hit.id, spd_lbl_r, tr("Click to reset speed to 1.00x"));
        }
        if spd_hit.clicked() && has_track {
            self.v.stem.speed = 1.0;
        }
        text(&mut ui, spd_lbl_r, &format!("{:.2}x", self.v.stem.speed), 11.5, Weight::Semibold, if (self.v.stem.speed - 1.0).abs() > 0.01 { accent } else { muted_color() });

        let spd_slid_r = rect(spd_lbl_r.right() + 4., row2.top() + 8., (spd_area_w - 44.).max(40.), 22.);
        let mut speed = self.v.stem.speed;
        let spd_slid = ui.in_rect("stem-speed-slider", spd_slid_r, |ui| {
            ui.add(Slider::new(&mut speed, 0.5..=2.0).scale(0.55).width(spd_slid_r.width()).tint(accent).track_color(Color::white(0.18)))
        });
        ui.ctx.access_label(spd_slid.id, "Playback speed");
        if spd_slid.changed() && has_track {
            self.v.stem.speed = if (speed - 1.0).abs() < 0.03 { 1.0 } else { (speed * 20.0).round() / 20.0 };
        }

        if pill(&mut ui, "stem-reset", rect(row2.right() - reset_w, row2.top(), reset_w, 38.), tr("Reset"), None, false) && has_track {
            self.v.stem.reset();
        }

        ui.enabled = prev_en;
        ui.opacity = prev_op;
        if self.v.stem != before_stem {
            self.player.send(PlayerCommand::SetStem(self.v.stem.clone()));
        }

        // Floating Style Popover with presets + swatches + 3D stage selector
        if self.v.stem_palette_open {
            let pop_w = 436.;
            let pop_h = 266.;
            let pop_r = if css::spotify() { 10. } else { 16. };
            let pop = rect((style_btn_r.right() - pop_w).max(card.left() + 20.), style_btn_r.bottom() + 8., pop_w, pop_h);
            if bg.clicked() && ui.ctx.input.pointer.is_some_and(|p| !pop.contains(p) && !style_btn_r.contains(p)) {
                self.v.stem_palette_open = false;
            }
            ui.painter().shadow(pop, pop_r, 24., Color::BLACK.alpha(0.55));
            if css::spotify() {
                ui.painter().fill(pop, pop_r, Color::hex(0x242424));
                ui.painter().stroke(pop, pop_r, 1., Color::white(0.10));
            } else if css::apple() {
                ui.painter().glass(&Glass::new(pop, pop_r, Material::blur(48.0)));
                ui.painter().fill(pop, pop_r, Color::gray(0.12).alpha(0.90));
                ui.painter().stroke(pop, pop_r, 1., Color::white(0.16));
            } else {
                let mut m = ui.ctx.theme.thick;
                m.blur = m.blur.max(36.0);
                ui.painter().glass(&Glass::new(pop, pop_r, m));
                ui.painter().fill(pop, pop_r, Color::gray(0.09).alpha(0.82));
                ui.painter().stroke(pop, pop_r, 1., Color::white(0.18));
            }

            let px = pop.left() + 16.;
            let row_x = px + 62.;
            let row_w = pop.right() - 16. - row_x;

            // Row 0: 1-Tap Style Presets
            text(&mut ui, rect(px, pop.top() + 18., 58., 22.), "Presets", 12., Weight::Semibold, muted_color());
            let pr_gap = 6.;
            let pr_w = (row_w - pr_gap * (STYLE_PRESETS.len() as f32 - 1.)) / STYLE_PRESETS.len() as f32;
            for (i, pr) in STYLE_PRESETS.iter().enumerate() {
                let sr = rect(row_x + i as f32 * (pr_w + pr_gap), pop.top() + 15., pr_w, 26.);
                let on = self.extra.stem_body == pr.body
                    && self.extra.stem_led == pr.led
                    && self.extra.stem_bg_color == pr.bg_color
                    && self.extra.stem_bg_shape == pr.bg_shape;
                if pill(&mut ui, ("stem-style-preset", i), sr, pr.name, None, on) {
                    self.extra.stem_body = pr.body;
                    self.extra.stem_led = pr.led;
                    self.extra.stem_bg_color = pr.bg_color;
                    self.extra.stem_bg_shape = pr.bg_shape;
                    self.save();
                }
            }

            // Row 1: Shell finish swatches
            text(&mut ui, rect(px, pop.top() + 62., 58., 22.), "Shell", 12., Weight::Semibold, muted_color());
            for (i, b) in BODY_FINISHES.iter().enumerate() {
                let c = Color::rgb((b.rgb[0] / 255.).clamp(0., 1.), (b.rgb[1] / 255.).clamp(0., 1.), (b.rgb[2] / 255.).clamp(0., 1.));
                let sr = rect(row_x + i as f32 * 34., pop.top() + 59., 26., 26.);
                let hit_r = ui.ctx.interact(id.with(("stem-body-sw", i)), sr, pop, layer, Sense::Click);
                ui.painter().fill(sr, 13., c);
                if self.extra.stem_body == i {
                    ui.painter().stroke(sr.expand(2.5), 15.5, 2., accent);
                    let check_col = if b.rgb[0] < 100. { WHITE } else { Color::hex(0x141416) };
                    ui.painter().icon(sr.center(), 12., Icon::Check, check_col);
                } else {
                    ui.painter().stroke(sr, 13., 1., Color::white(0.22));
                }
                if hit_r.hovered {
                    ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                    tooltip(ui.ctx, hit_r.id, sr, b.name);
                }
                if hit_r.clicked() {
                    self.extra.stem_body = i;
                    self.save();
                }
            }

            // Row 2: LED palette swatches (10 curated palettes)
            text(&mut ui, rect(px, pop.top() + 106., 58., 22.), "LEDs", 12., Weight::Semibold, muted_color());
            let led_step = (row_w - 24.) / (LED_PALETTES.len() - 1) as f32;
            for (i, p) in LED_PALETTES.iter().enumerate() {
                let sr = rect(row_x + i as f32 * led_step, pop.top() + 104., 24., 24.);
                let hit_r = ui.ctx.interact(id.with(("stem-led-sw", i)), sr, pop, layer, Sense::Click);
                ui.painter().gradient(sr, 12., Color::hex(p.stops[0]), Color::hex(p.stops[3]), vec2(1., 1.));
                if self.extra.stem_led == i {
                    ui.painter().stroke(sr.expand(2.5), 14.5, 2., accent);
                    ui.painter().icon(sr.center(), 11., Icon::Check, Color::hex(0x141416));
                } else {
                    ui.painter().stroke(sr, 12., 1., Color::white(0.22));
                }
                if hit_r.hovered {
                    ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                    tooltip(ui.ctx, hit_r.id, sr, p.name);
                }
                if hit_r.clicked() {
                    self.extra.stem_led = i;
                    self.save();
                }
            }

            // Row 3: Backdrop color swatches (existing dark + brighter studio tones)
            text(&mut ui, rect(px, pop.top() + 150., 58., 22.), "Backdrop", 12., Weight::Semibold, muted_color());
            let bg_step = (row_w - 24.) / (BG_COLORS.len() - 1) as f32;
            for (i, c) in BG_COLORS.iter().enumerate() {
                let sr = rect(row_x + i as f32 * bg_step, pop.top() + 148., 24., 24.);
                let hit_r = ui.ctx.interact(id.with(("stem-bg-sw", i)), sr, pop, layer, Sense::Click);
                if i == 0 {
                    ui.painter().fill(sr, 12., accent_color());
                } else {
                    ui.painter().gradient(sr, 12., Color::hex(c.top), Color::hex(c.bottom), vec2(0., 1.));
                }
                let dark_sw = i > 0 && ((c.top >> 16) & 0xff) < 160;
                if self.extra.stem_bg_color == i {
                    ui.painter().stroke(sr.expand(2.5), 14.5, 2., WHITE);
                    ui.painter().icon(sr.center(), 11., Icon::Check, if dark_sw || i == 0 { WHITE } else { Color::hex(0x141416) });
                } else {
                    ui.painter().stroke(sr, 12., 1., Color::white(0.22));
                }
                if hit_r.hovered {
                    ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                    tooltip(ui.ctx, hit_r.id, sr, c.name);
                }
                if hit_r.clicked() {
                    self.extra.stem_bg_color = i;
                    self.save();
                }
            }

            // Row 4: 3D Stage presets (complete names, no ellipsis)
            text(&mut ui, rect(px, pop.top() + 194., 58., 22.), "Stage", 12., Weight::Semibold, muted_color());
            let sh_gap = 6.;
            let sh_w = (row_w - sh_gap * (BG_SHAPES.len() as f32 - 1.)) / BG_SHAPES.len() as f32;
            for (i, name) in BG_SHAPES.iter().enumerate() {
                let sr = rect(row_x + i as f32 * (sh_w + sh_gap), pop.top() + 192., sh_w, 26.);
                if pill(&mut ui, ("stem-bgs", i), sr, name, None, self.extra.stem_bg_shape == i) {
                    self.extra.stem_bg_shape = i;
                    self.save();
                }
            }
            text(&mut ui, rect(px, pop.bottom() - 26., pop_w - 32., 16.), "Tip: Drag the 3D puck to tilt, or use Space / 1-4 / L / R.", 10.5, Weight::Regular, muted_color());
        }
    }
}
