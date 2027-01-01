//! Apple Music–style shareable lyric cards: line picker (1–4 lines), frosted blurred album backdrop,
//! brand switch (Oxify / Apple Music), copy text, and crisp @2x PNG export.

use super::*;
use std::sync::{Arc, Mutex};

const MAX_LINES: usize = 4;
const OXIFY_LOGO_PNG: &[u8] = include_bytes!("../../../assets/oxify_logo_512.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardRatio {
    Story,    // 9:16 (Instagram Story: 1080x1920)
    Square,   // 1:1  (1080x1080)
    Portrait, // 4:5  (Instagram Portrait: 1080x1350)
    TwoThree, // 2:3  (1080x1620)
    Wide,     // 16:9 (1280x720)
}

impl CardRatio {
    pub const ALL: [Self; 5] = [Self::Story, Self::Square, Self::Portrait, Self::TwoThree, Self::Wide];
    pub const LABELS: [&'static str; 5] = ["9:16", "1:1", "4:5", "2:3", "16:9"];

    pub fn from_index(idx: u8) -> Self {
        Self::ALL.get(idx as usize).copied().unwrap_or(Self::Story)
    }

    pub fn aspect(self) -> f32 {
        match self {
            Self::Story => 9.0 / 16.0,
            Self::Square => 1.0,
            Self::Portrait => 4.0 / 5.0,
            Self::TwoThree => 2.0 / 3.0,
            Self::Wide => 16.0 / 9.0,
        }
    }

    /// Logical canvas size rendered at @2x for crisp high-res PNG export.
    pub fn export_size(self) -> (u32, u32) {
        match self {
            Self::Story => (540, 960),
            Self::Square => (540, 540),
            Self::Portrait => (540, 675),
            Self::TwoThree => (540, 810),
            Self::Wide => (640, 360),
        }
    }

    pub fn fit_rect(self, bounds: Rect) -> Rect {
        let target = self.aspect();
        let avail = bounds.width() / bounds.height().max(1.0);
        let (w, h) = if avail > target {
            (bounds.height() * target, bounds.height())
        } else {
            (bounds.width(), bounds.width() / target)
        };
        Rect::from_center_size(bounds.center(), vec2(w.max(80.), h.max(80.)))
    }
}

#[derive(Clone)]
pub struct LyricCardModal {
    pub song: Track,
    pub lines: Vec<String>,
    pub is_rtl: bool,
    pub start: usize,
    pub end: usize,
    pub status: Arc<Mutex<Option<String>>>,
    pub exporting: Arc<std::sync::atomic::AtomicBool>,
    pub oxify_icon: Option<ImageId>,
    pub blur_bg: Option<ImageId>,
    pub blur_tried: bool,
}

impl LyricCardModal {
    pub fn open(song: Track, lyrics: &lyrics::Lyrics, focus_line: Option<usize>) -> Option<Self> {
        let mut lines = Vec::new();
        let mut focus_idx = 0usize;
        for (raw_idx, line) in lyrics.lines.iter().enumerate() {
            let trimmed = line.words.trim();
            if trimmed.is_empty() {
                continue;
            }
            if focus_line == Some(raw_idx) {
                focus_idx = lines.len();
            }
            lines.push(trimmed.to_string());
        }
        if lines.is_empty() {
            return None;
        }
        let end = (focus_idx + 1).min(lines.len() - 1);
        Some(Self {
            song,
            lines,
            is_rtl: lyrics.is_rtl,
            start: focus_idx,
            end,
            status: Arc::new(Mutex::new(None)),
            exporting: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            oxify_icon: None,
            blur_bg: None,
            blur_tried: false,
        })
    }

    pub fn select(&mut self, idx: usize) {
        if idx >= self.lines.len() {
            return;
        }
        if idx >= self.start && idx <= self.end {
            self.start = idx;
            self.end = idx;
        } else if idx < self.start && self.end - idx < MAX_LINES {
            self.start = idx;
        } else if idx > self.end && idx - self.start < MAX_LINES {
            self.end = idx;
        } else {
            self.start = idx;
            self.end = idx;
        }
    }

    pub fn selected_lines(&self) -> &[String] {
        let s = self.start.min(self.lines.len().saturating_sub(1));
        let e = self.end.min(self.lines.len().saturating_sub(1)).max(s);
        &self.lines[s..=e]
    }

    pub fn formatted_text(&self) -> String {
        let body = self.selected_lines().join("\n");
        if self.song.artist_names.is_empty() {
            format!("{body}\n— {}", self.song.title)
        } else {
            format!("{body}\n— {}, {}", self.song.title, self.song.artist_names)
        }
    }
}

fn load_oxify_icon_rgba() -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(OXIFY_LOGO_PNG)
        .ok()?
        .resize_exact(48, 48, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let (w, h) = img.dimensions();
    Some((w, h, img.into_raw()))
}

fn load_cached_cover(urls: &[String]) -> Option<image::DynamicImage> {
    urls.iter()
        .filter_map(|u| cover_cache::load(u))
        .find_map(|raw| image::load_from_memory(&raw).ok())
}

/// Builds a silky, cover-aware ambient mesh texture from album artwork (balanced luminance + gentle saturation).
fn build_ambient_backdrop(dyn_img: &image::DynamicImage) -> (u32, u32, Vec<u8>) {
    let mut blurred = dyn_img
        .resize_exact(96, 96, image::imageops::FilterType::Triangle)
        .blur(9.5)
        .to_rgba8();
    let (w, h) = blurred.dimensions();
    let pixels = blurred.as_mut();

    let mut lum_sum = 0.0f32;
    let count = (w * h).max(1) as f32;
    for px in pixels.chunks_exact(4) {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        lum_sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
    }
    let avg_lum = lum_sum / count;
    // Keep white covers in a pleasant mid-grey (~0.42) and lift very dark covers slightly so colors glow.
    let lum_scale = if avg_lum > 0.45 {
        0.44 / avg_lum
    } else if avg_lum < 0.16 && avg_lum > 0.01 {
        (0.18 / avg_lum).min(1.65)
    } else {
        1.0
    };

    for px in pixels.chunks_exact_mut(4) {
        let r = (px[0] as f32 / 255.0) * lum_scale;
        let g = (px[1] as f32 / 255.0) * lum_scale;
        let b = (px[2] as f32 / 255.0) * lum_scale;
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let sat = 1.22;
        let clamp_u8 = |v: f32| (v.clamp(0.0, 0.85) * 255.0).round() as u8;
        px[0] = clamp_u8(l + (r - l) * sat);
        px[1] = clamp_u8(l + (g - l) * sat);
        px[2] = clamp_u8(l + (b - l) * sat);
        px[3] = 255;
    }
    (w, h, blurred.into_raw())
}

/// Clamps `c` luminance into a comfortable mid-dark ambient range so neither white nor black covers break contrast.
fn ambient_cover_tone(c: Color) -> Color {
    let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let target = lum.clamp(0.18, 0.44);
    let scale = if lum > 0.001 { target / lum } else { 1.0 };
    let mix = |v: f32| (v * scale).clamp(0.08, 0.62);
    Color::rgba(mix(c.r), mix(c.g), mix(c.b), 1.0)
}

fn draw_backdrop_with(
    p: &mut rust_glass::Painter,
    backdrop: Rect,
    bg_radius: f32,
    base: Color,
    blurred_bg: Option<ImageId>,
) {
    let prev_clip = p.clip;
    p.clip = prev_clip.intersect(backdrop);
    let tone = ambient_cover_tone(base);
    let top_c = tone.lerp(Color::gray(0.30), 0.28);
    let bot_c = tone.lerp(Color::gray(0.14), 0.32);
    p.gradient(backdrop, bg_radius, top_c, bot_c, vec2(0.18, 1.));
    if let Some(bg_tex) = blurred_bg {
        let side = backdrop.width().max(backdrop.height()) * 1.28;
        let bg_rect = Rect::from_center_size(backdrop.center(), Vec2::splat(side));
        p.image(bg_rect, 0., bg_tex, rect(0.06, 0.06, 0.88, 0.88), Color::WHITE);
        p.fill(backdrop, bg_radius, Color::black(0.10));
    } else {
        let base_lum = 0.2126 * base.r + 0.7152 * base.g + 0.0722 * base.b;
        let scrim = (0.16 + base_lum * 0.22).clamp(0.16, 0.36);
        p.fill(backdrop, bg_radius, Color::black(scrim));
    }
    p.clip = prev_clip;
}

/// Draws the Apple Music–style lyric card inside `backdrop` using a cover-aware blurred backdrop and two-tone frosted glass card.
#[allow(clippy::too_many_arguments)]
fn draw_card_with(
    ui: &mut Ui,
    backdrop: Rect,
    bg_radius: f32,
    draw_bg: bool,
    base: Color,
    blurred_bg: Option<ImageId>,
    lines: &[String],
    is_rtl: bool,
    title: &str,
    artist: &str,
    apple_brand: bool,
    oxify_icon: Option<ImageId>,
    draw_art: impl FnOnce(&mut Ui, Rect),
) -> f32 {
    let prev_clip = ui.clip;
    if draw_bg {
        draw_backdrop_with(&mut ui.painter(), backdrop, bg_radius, base, blurred_bg);
    }

    // 2. Card layout & typography (scales cleanly across 9:16, 1:1, 4:5, 2:3, and 16:9)
    let k = (backdrop.width() / 420.).min(backdrop.height() / 360.).clamp(0.55, 1.12);
    let max_card_w = (backdrop.width() * 0.82).min(backdrop.width() - 28. * k).max(180.);
    let card_w = (400. * k).min(max_card_w);
    let radius = (card_w * 0.052).clamp(14., 24.);
    let pad_x = (24. * k).clamp(14., 26.);
    let pad_top = (22. * k).clamp(12., 24.);
    let pad_bot = (22. * k).clamp(12., 24.);
    let text_w = (card_w - pad_x * 2.).max(100.);

    let base_font = match lines.len() {
        1..=2 => 23.5,
        3 => 21.0,
        _ => 19.0,
    };
    let font_size = (base_font * k).clamp(12.5, 24.);
    let align = if is_rtl { TextAlign::Right } else { TextAlign::Left };
    let style = TextStyle::new(font_size).weight(Weight::Bold).wrap(text_w).align(align);
    let layouts: Vec<_> = lines.iter().map(|s| ui.layout_text(s, &style)).collect();
    let line_gap = (5. * k).clamp(2.5, 6.);
    let lyrics_h: f32 = layouts.iter().map(|l| l.size.y).sum::<f32>()
        + (layouts.len().saturating_sub(1) as f32) * line_gap;

    // Footer metadata (supports 2-line wrapped titles like Apple Music)
    let art_size = (58. * k).clamp(36., 60.);
    let art_gap = (14. * k).clamp(8., 16.);
    let meta_w = (card_w - pad_x * 2. - art_size - art_gap).max(60.);
    let title_sz = (15. * k).clamp(11., 15.5);
    let artist_sz = (14. * k).clamp(10., 14.5);
    let brand_sz = (13. * k).clamp(9.5, 13.5);
    let title_l = clamp(ui, title, title_sz, Weight::Bold, meta_w, 2);
    let artist_l = clamp(ui, artist, artist_sz, Weight::Regular, meta_w, 1);
    let brand_h = (15. * k).clamp(11., 16.);
    let stack_h = title_l.size.y + 2. * k + artist_l.size.y + 3. * k + brand_h;
    let footer_h = (stack_h.max(art_size) + 32. * k).max(60.);

    let card_h = pad_top + lyrics_h + pad_bot + footer_h;
    let card = Rect::from_center_size(backdrop.center(), vec2(card_w, card_h));

    // 3. Two-tone translucent frosted card (lets cover-aware backdrop colors glow through consistently in preview & export)
    ui.painter().shadow(card, radius, 28., Color::black(0.32));
    ui.painter().fill(card, radius, Color::rgba(0.06, 0.06, 0.07, 0.48));

    // Lyrics block
    let mut y = card.top() + pad_top;
    for l in &layouts {
        let x = if is_rtl { card.right() - pad_x - l.size.x } else { card.left() + pad_x };
        ui.painter().text(vec2(x, y), l, WHITE);
        y += l.size.y + line_gap;
    }

    // Darker translucent footer band (natural step, no white hairline divider)
    let foot = rect(card.left(), card.bottom() - footer_h, card.width(), footer_h);
    ui.clip = prev_clip.intersect(foot);
    ui.painter().fill(card, radius, Color::black(0.24));
    ui.clip = prev_clip;

    let art_r = rect(foot.left() + pad_x, foot.center().y - art_size * 0.5, art_size, art_size);
    draw_art(ui, art_r);

    let meta_x = art_r.right() + art_gap;
    let mut my = foot.center().y - stack_h * 0.5;
    ui.painter().text(vec2(meta_x, my), &title_l, WHITE);
    my += title_l.size.y + 2. * k;
    ui.painter().text(vec2(meta_x, my), &artist_l, Color::white(0.80));
    my += artist_l.size.y + 3. * k;

    let brand_color = Color::white(0.54);
    let icon_sz = (12. * k).clamp(9., 13.);
    if apple_brand {
        ui.painter().icon(vec2(meta_x + icon_sz * 0.42, my + brand_h * 0.48), icon_sz, Icon::AppleLogo, brand_color);
        text(ui, rect(meta_x + icon_sz + 1., my, meta_w - icon_sz - 1., brand_h + 2.), "Music", brand_sz, Weight::Semibold, brand_color);
    } else if let Some(ox_tex) = oxify_icon {
        let icon_r = rect(meta_x, my + 1., icon_sz + 1., icon_sz + 1.);
        ui.painter().image(icon_r, 3., ox_tex, rect(0., 0., 1., 1.), Color::white(0.82));
        text(ui, rect(meta_x + icon_sz + 5., my, meta_w - icon_sz - 5., brand_h + 2.), "Oxify", brand_sz, Weight::Semibold, brand_color);
    } else {
        ui.painter().icon(vec2(meta_x + icon_sz * 0.45, my + brand_h * 0.48), icon_sz, Icon::Note, brand_color);
        text(ui, rect(meta_x + icon_sz + 3., my, meta_w - icon_sz - 3., brand_h + 2.), "Oxify", brand_sz, Weight::Semibold, brand_color);
    }

    card_h
}

/// Renders the card offscreen at @2x and saves it as a PNG file.
#[allow(clippy::too_many_arguments)]
fn export_card_png(
    path: String,
    ratio: CardRatio,
    base: Color,
    lines: Vec<String>,
    is_rtl: bool,
    title: String,
    artist: String,
    apple_brand: bool,
    cover_urls: Vec<String>,
    status: Arc<Mutex<Option<String>>>,
    exporting: Arc<std::sync::atomic::AtomicBool>,
) {
    struct CardExport {
        base: Color,
        lines: Vec<String>,
        is_rtl: bool,
        title: String,
        artist: String,
        apple_brand: bool,
        cover_rgba: Option<(u32, u32, Vec<u8>)>,
        blur_rgba: Option<(u32, u32, Vec<u8>)>,
        oxify_rgba: Option<(u32, u32, Vec<u8>)>,
        tex: Option<ImageId>,
        blur_tex: Option<ImageId>,
        oxify_tex: Option<ImageId>,
    }
    impl App for CardExport {
        fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
            if self.tex.is_none() {
                if let Some((w, h, bytes)) = self.cover_rgba.take() {
                    self.tex = Some(ctx.add_image(w, h, bytes));
                }
            }
            if self.blur_tex.is_none() {
                if let Some((w, h, bytes)) = self.blur_rgba.take() {
                    self.blur_tex = Some(ctx.add_image(w, h, bytes));
                }
            }
            if self.oxify_tex.is_none() {
                if let Some((w, h, bytes)) = self.oxify_rgba.take() {
                    self.oxify_tex = Some(ctx.add_image(w, h, bytes));
                }
            }
            let a = ctx.screen;
            draw_backdrop_with(&mut ctx.background(), a, 0., self.base, self.blur_tex);
            region(ctx, "lyric-card-export", a, |ui| {
                let tex = self.tex;
                let blur_tex = self.blur_tex;
                let oxify_tex = self.oxify_tex;
                let base = self.base;
                draw_card_with(
                    ui,
                    a,
                    0.,
                    false,
                    base,
                    blur_tex,
                    &self.lines,
                    self.is_rtl,
                    &self.title,
                    &self.artist,
                    self.apple_brand,
                    oxify_tex,
                    |ui, art_r| {
                        if let Some(tex) = tex {
                            ui.painter().image(art_r, 8., tex, rect(0., 0., 1., 1.), Color::WHITE);
                        } else {
                            ui.painter().fill(art_r, 8., base.lerp(Color::black(1.), 0.35));
                            ui.painter().icon(art_r.center(), 24., Icon::Music, Color::white(0.6));
                        }
                    },
                );
            });
        }
    }

    let (cover_rgba, blur_rgba) = load_cached_cover(&cover_urls)
        .map(|dyn_img| {
            let full = dyn_img.to_rgba8();
            let (fw, fh) = full.dimensions();
            let ambient = build_ambient_backdrop(&dyn_img);
            (Some((fw, fh, full.into_raw())), Some(ambient))
        })
        .unwrap_or((None, None));
    let oxify_rgba = if apple_brand { None } else { load_oxify_icon_rgba() };

    let (w, est_h) = ratio.export_size();
    let scale = 2u32;
    let res = (|| -> Result<(), String> {
        let mut host = rust_glass::headless::Headless::new(w * scale, est_h * scale, scale as f32)?;
        host.ctx.theme.dark = true;
        let mut app = CardExport {
            base,
            lines,
            is_rtl,
            title,
            artist,
            apple_brand,
            cover_rgba,
            blur_rgba,
            oxify_rgba,
            tex: None,
            blur_tex: None,
            oxify_tex: None,
        };
        host.settle(&mut app, 0.25);
        let pixels = host.pixels();
        let expected = (w * scale * est_h * scale * 4) as usize;
        if pixels.len() != expected {
            return Err(format!("unexpected framebuffer size: {} != {}", pixels.len(), expected));
        }
        image::save_buffer(&path, &pixels, w * scale, est_h * scale, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())
    })();

    *status.lock().unwrap() = Some(match res {
        Ok(()) => tr("Saved PNG image").to_string(),
        Err(e) => format!("{}: {e}", tr("Export failed")),
    });
    exporting.store(false, std::sync::atomic::Ordering::Relaxed);
}

impl Desk {
    /// Opens the Apple Music–style Share Lyrics preview modal for `song` if lyrics are loaded.
    pub fn open_lyric_card(&mut self, song: &Track, focus_line: Option<usize>) {
        let key = Route::Lyrics(song.uri.clone());
        let Some(Page::Lyrics(l)) = self.pages.get(&key).map(AsRef::as_ref) else {
            return;
        };
        if let Some(modal) = LyricCardModal::open(song.clone(), l, focus_line) {
            self.v.lyric_card = Some(modal);
        }
    }

    pub(crate) fn lyric_card_modal(&mut self, ctx: &mut Context) {
        let Some(mut modal) = self.v.lyric_card.take() else {
            return;
        };
        if modal.oxify_icon.is_none() {
            if let Some((w, h, bytes)) = load_oxify_icon_rgba() {
                modal.oxify_icon = Some(ctx.add_image(w, h, bytes));
            }
        }
        let cover_urls: Vec<String> = modal.song.art.sources.iter().map(|s| s.url.clone()).collect();
        if modal.blur_bg.is_none() {
            if let Some(dyn_img) = load_cached_cover(&cover_urls) {
                let (w, h, bytes) = build_ambient_backdrop(&dyn_img);
                modal.blur_bg = Some(ctx.add_image(w, h, bytes));
            } else if !modal.blur_tried {
                modal.blur_tried = true;
            }
        }
        let s = ctx.screen;
        let id = Id::new("lyric-card-modal");
        let layer = ctx.layer(id, Order::Modal);

        let bg = ctx.interact(id.with("backdrop"), s, s, layer, Sense::Click);
        ctx.painter(layer, s).fill(s, 0., Color::BLACK.alpha(0.76));

        let card_w = (s.width() - 48.).clamp(620., 940.);
        let card_h = (s.height() - 48.).clamp(480., 640.);
        let box_r = Rect::from_center_size(s.center(), vec2(card_w, card_h));
        let mut ui = Ui::new(ctx, layer, id, box_r);

        if css::spotify() {
            ui.painter().fill(box_r, 24., Color::hex(0x181818));
            ui.painter().stroke(box_r, 24., 1., Color::white(0.08));
        } else if css::apple() {
            ui.painter().glass(&Glass::new(box_r, 24., Material::blur(56.0)));
            ui.painter().fill(box_r, 24., Color::gray(0.11).alpha(0.84));
            ui.painter().stroke(box_r, 24., 1., Color::white(0.14));
        } else {
            let mut m = ui.ctx.theme.thick;
            m.blur = m.blur.max(40.0);
            ui.painter().glass(&Glass::new(box_r, 24., m));
            ui.painter().fill(box_r, 24., Color::gray(0.08).alpha(0.62));
            ui.painter().stroke(box_r, 24., 1., Color::white(0.16));
        }

        let head = rect(box_r.left() + 26., box_r.top() + 20., box_r.width() - 52., 36.);
        text(&mut ui, head, tr("Share lyrics"), 20., Weight::Bold, WHITE);
        let hint_r = rect(head.left() + 140., head.top() + 6., head.width() - 190., 24.);
        text(&mut ui, hint_r, tr("Select 1-4 lines"), 13., Weight::Medium, muted_color());
        let close_r = rect(head.right() - 34., head.top() + 1., 34., 34.);
        let outside = bg.clicked() && ui.ctx.input.pointer.is_some_and(|p| !box_r.contains(p));
        if icon(&mut ui, "lc-close", close_r, Icon::Close, tr("Close"), false) || outside {
            if let Some(old) = modal.oxify_icon.take() {
                ui.ctx.remove_image(old);
            }
            if let Some(old) = modal.blur_bg.take() {
                ui.ctx.remove_image(old);
            }
            return;
        }

        let body_top = head.bottom() + 14.;
        let body_h = box_r.bottom() - 78. - body_top;
        let picker_w = (box_r.width() * 0.38).clamp(220., 330.);
        let picker_r = rect(box_r.left() + 26., body_top, picker_w, body_h);
        let preview_r = rect(picker_r.right() + 20., body_top, box_r.right() - 26. - (picker_r.right() + 20.), body_h);

        // Left: Interactive lyric line picker
        ui.painter().fill(picker_r, 14., Color::white(0.04));
        let mut clicked_idx = None;
        ui.in_rect("lc-lines", picker_r.shrink(8.), |ui| {
            ScrollArea::new().id("lc-scroll").height(ui.available_height()).fade(6., 12.).show(ui, |ui| {
                ui.spacing = 4.;
                let w = ui.available_width();
                for (idx, line) in modal.lines.iter().enumerate() {
                    let selected = idx >= modal.start && idx <= modal.end;
                    let l = ui.layout_text(line, &TextStyle::new(13.5).weight(if selected { Weight::Semibold } else { Weight::Regular }).wrap(w - 24.));
                    let a = row(ui, (l.size.y + 14.).max(32.));
                    let (r, h) = hit(ui, ("lc-line", idx), a, line);
                    let fill = if selected {
                        accent_color().alpha(0.28 + 0.10 * h)
                    } else {
                        Color::white(0.06 * h)
                    };
                    ui.painter().fill(a, 9., fill);
                    if selected {
                        ui.painter().stroke(a, 9., 1., accent_color().alpha(0.65));
                    }
                    ui.painter().text(
                        vec2(a.left() + 12., a.center().y - l.size.y * 0.5),
                        &l,
                        if selected { WHITE } else { text_color().fade(0.82) },
                    );
                    if r.clicked() {
                        clicked_idx = Some(idx);
                    }
                }
            });
        });
        if let Some(idx) = clicked_idx {
            modal.select(idx);
        }

        // Right: Ratio selector + Live Apple Music–style card preview
        let mut ratio_idx = (self.extra.lyric_card_ratio as usize).min(CardRatio::ALL.len() - 1);
        let ratio_bar = rect(preview_r.center().x - 150., preview_r.top(), 300., 30.);
        if ui
            .in_rect("lc-ratio", ratio_bar, |ui| {
                ui.add(Segmented::new(&mut ratio_idx, &CardRatio::LABELS).width(300.))
            })
            .changed()
        {
            self.extra.lyric_card_ratio = ratio_idx as u8;
            self.save();
        }
        let ratio = CardRatio::from_index(ratio_idx as u8);
        let stage_r = rect(preview_r.left(), ratio_bar.bottom() + 10., preview_r.width(), (preview_r.bottom() - (ratio_bar.bottom() + 10.)).max(120.));
        ui.painter().fill(stage_r, 16., Color::black(0.28));
        let canvas_r = ratio.fit_rect(stage_r.shrink(8.));

        let base = self.cover_color(Some((&modal.song.art, modal.song.color)));
        let blurred_bg = modal.blur_bg.or_else(|| (!css::spotify()).then(|| self.art.blurred(&modal.song.art)).flatten());
        let sel_lines: Vec<String> = modal.selected_lines().to_vec();
        let title = modal.song.title.clone();
        let artist = modal.song.artist_names.clone();
        let song_art = modal.song.art.clone();
        let apple_brand = self.extra.lyric_card_apple_brand;
        let oxify_icon = modal.oxify_icon;
        ui.in_rect("lc-preview", canvas_r, |ui| {
            draw_card_with(
                ui,
                canvas_r,
                14.,
                true,
                base,
                blurred_bg,
                &sel_lines,
                modal.is_rtl,
                &title,
                &artist,
                apple_brand,
                oxify_icon,
                |ui, art_r| {
                    self.cover(ui, art_r, &song_art, false, Icon::Music);
                },
            );
        });

        // Bottom actions: Brand toggle (Oxify / Apple Music), Status, Copy text, Save image
        let bar = rect(box_r.left() + 26., box_r.bottom() - 62., box_r.width() - 52., 40.);
        let mut brand_idx = usize::from(self.extra.lyric_card_apple_brand);
        let brand_r = rect(bar.left(), bar.top() + 2., 210., 34.);
        if ui
            .in_rect("lc-brand", brand_r, |ui| {
                ui.add(Segmented::new(&mut brand_idx, &["Oxify", "Apple Music"]).width(210.))
            })
            .changed()
        {
            self.extra.lyric_card_apple_brand = brand_idx == 1;
            self.save();
        }

        let exporting = modal.exporting.load(std::sync::atomic::Ordering::Relaxed);
        if exporting {
            ui.ctx.request_repaint();
        }
        if let Some(msg) = modal.status.lock().unwrap().as_ref() {
            text(
                &mut ui,
                rect(brand_r.right() + 14., bar.top(), (bar.width() - 520.).max(80.), 40.),
                msg,
                13.,
                Weight::Medium,
                accent_color(),
            );
        }

        let save_w = 148.;
        let copy_w = 132.;
        let save_r = rect(bar.right() - save_w, bar.top(), save_w, 38.);
        let copy_r = rect(save_r.left() - copy_w - 10., bar.top(), copy_w, 38.);

        if pill(&mut ui, "lc-copy", copy_r, tr("Copy text"), Some(Icon::Copy), false) {
            ui.ctx.copy_text(modal.formatted_text());
            *modal.status.lock().unwrap() = Some(tr("Copied").to_string());
        }

        let save_lbl = if exporting { tr("Saving…") } else { tr("Save image") };
        if pill(&mut ui, "lc-save", save_r, save_lbl, Some(Icon::Download), exporting) && !exporting {
            let safe_title: String = modal
                .song
                .title
                .chars()
                .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' })
                .collect();
            let default_name = format!("{} - Lyrics.png", safe_title.trim());
            let status = modal.status.clone();
            let exp_flag = modal.exporting.clone();
            exp_flag.store(true, std::sync::atomic::Ordering::Relaxed);
            std::thread::spawn(move || {
                if let Some(path) = native::save_png(&default_name) {
                    export_card_png(
                        path,
                        ratio,
                        base,
                        sel_lines,
                        modal.is_rtl,
                        title,
                        artist,
                        apple_brand,
                        cover_urls,
                        status,
                        exp_flag,
                    );
                } else {
                    exp_flag.store(false, std::sync::atomic::Ordering::Relaxed);
                }
            });
        }

        self.v.lyric_card = Some(modal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyric_card_selects_up_to_four_lines_and_formats() {
        let mut l = lyrics::Lyrics::default();
        for w in ["Line 1", "", "Line 2", "Line 3", "Line 4", "Line 5"] {
            l.lines.push(lyrics::LyricLine {
                words: w.into(),
                ..Default::default()
            });
        }
        let mut song = Track::default();
        song.title = "evermore".into();
        song.artist_names = "Taylor Swift".into();

        let mut modal = LyricCardModal::open(song, &l, Some(0)).unwrap();
        assert_eq!(modal.selected_lines(), &["Line 1", "Line 2"]);

        modal.select(3);
        assert_eq!(modal.selected_lines(), &["Line 1", "Line 2", "Line 3", "Line 4"]);

        modal.select(4);
        assert_eq!(modal.selected_lines(), &["Line 5"]);
        assert_eq!(modal.formatted_text(), "Line 5\n— evermore, Taylor Swift");
    }

    #[test]
    fn ambient_backdrop_scales_white_covers_and_keeps_color() {
        let white = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            32,
            32,
            image::Rgba([255, 255, 255, 255]),
        ));
        let (w, h, bytes) = build_ambient_backdrop(&white);
        assert_eq!((w, h), (96, 96));
        assert_eq!(bytes.len(), 96 * 96 * 4);
        assert!(bytes[0] < 160, "white cover should settle to mid-grey, got {}", bytes[0]);

        let warm = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            32,
            32,
            image::Rgba([220, 90, 30, 255]),
        ));
        let (_, _, warm_bytes) = build_ambient_backdrop(&warm);
        assert!(warm_bytes[0] > warm_bytes[2], "warm cover hue should be preserved");
    }

    #[test]
    fn card_ratios_fit_and_export_standard_sizes() {
        assert_eq!(CardRatio::Story.export_size(), (540, 960));
        assert_eq!(CardRatio::Square.export_size(), (540, 540));
        assert_eq!(CardRatio::Portrait.export_size(), (540, 675));
        assert_eq!(CardRatio::TwoThree.export_size(), (540, 810));
        assert_eq!(CardRatio::Wide.export_size(), (640, 360));

        let bounds = rect(0., 0., 400., 400.);
        let story = CardRatio::Story.fit_rect(bounds);
        assert!((story.width() / story.height() - 9.0 / 16.0).abs() < 0.01);
        let wide = CardRatio::Wide.fit_rect(bounds);
        assert!((wide.width() / wide.height() - 16.0 / 9.0).abs() < 0.01);
    }
}
