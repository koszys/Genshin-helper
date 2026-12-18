//! Click-through, non-activating Win32 layered Binding Cheat Sheet overlay.
//!
//! Displays live Keyboard & Controller bindings over the game window on toggle
//! (`hotkey_cheat_sheet` / `"cheat_sheet"`) with zero D3D/DXGI contention.

use crate::fonts::{FontWeightRole, HudFonts, TextAlign, TextEffect, TextStyle};
use crate::layered::{
    LayeredHandler, LayeredWindowConfig, LayeredWindowCtx, LayeredWindowHost,
    query_monitor_work_area,
};
use crate::{HudError, HudResult};
use cosmic_text::{Ellipsize, Wrap};
use gh_core::frame::RectI32;
use gh_win32::capture::WindowFinder;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tiny_skia::{
    FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

pub const WM_APP_CHEAT_SHOW: u32 = WM_APP + 11;
pub const WM_APP_CHEAT_HIDE: u32 = WM_APP + 12;

const CARD_FILL: [u8; 4] = [18, 22, 32, 240];
const CARD_BORDER: [u8; 4] = [211, 188, 142, 190];
const HEADER_RULE: [u8; 4] = [211, 188, 142, 58];
const ROW_STRIPE: [u8; 4] = [255, 255, 255, 10];
const TITLE_COLOR: [u8; 4] = [242, 236, 224, 255];
const MUTED_COLOR: [u8; 4] = [164, 173, 189, 255];
const ACCENT_GOLD: [u8; 4] = [232, 194, 122, 255];
const KB_FILL_ACTIVE: [u8; 4] = [29, 49, 68, 220];
const KB_BORDER_ACTIVE: [u8; 4] = [103, 212, 245, 165];
const KB_TEXT_ACTIVE: [u8; 4] = [138, 226, 252, 255];
const KB_FILL_DIM: [u8; 4] = [28, 34, 46, 180];
const KB_BORDER_DIM: [u8; 4] = [110, 126, 148, 95];
const KB_TEXT_DIM: [u8; 4] = [168, 178, 194, 220];
const PAD_FILL_ACTIVE: [u8; 4] = [44, 34, 68, 225];
const PAD_BORDER_ACTIVE: [u8; 4] = [156, 138, 248, 175];
const PAD_TEXT_ACTIVE: [u8; 4] = [205, 192, 255, 255];
const PAD_FILL_DIM: [u8; 4] = [33, 30, 44, 175];
const PAD_BORDER_DIM: [u8; 4] = [130, 118, 170, 85];
const PAD_TEXT_DIM: [u8; 4] = [162, 156, 188, 210];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheatSheetRow {
    pub action: String,
    pub label: String,
    pub kb_combo: String,
    pub pad_combo: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheatSheetScene {
    pub title: String,
    pub close_hint: String,
    pub col_action: String,
    pub col_kb: String,
    pub col_pad: String,
    pub device_badge: String,
    pub prefer_controller: bool,
    pub show_controller_col: bool,
    pub rows: Vec<CheatSheetRow>,
    pub anchor_rect: Option<RectI32>,
}

fn build_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.max(0.0).min((w * 0.5).min(h * 0.5));
    let mut pb = PathBuilder::new();
    if r <= 0.01 {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
        return pb.finish();
    }
    let k = 0.552_284_8 * r;
    let x1 = x + w;
    let y1 = y + h;

    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn compute_cheat_sheet_scale(anchor_rect: Option<RectI32>, screen_h: i32) -> f32 {
    let ref_h = anchor_rect
        .filter(|r| r.height > 120)
        .map(|r| r.height)
        .unwrap_or_else(|| if screen_h > 0 { screen_h } else { 1080 });
    ((ref_h as f32) / 1080.0).clamp(0.82, 1.85)
}

pub fn compute_cheat_sheet_position(
    card_w: i32,
    card_h: i32,
    anchor_rect: Option<RectI32>,
    screen_dims: (i32, i32),
) -> (i32, i32) {
    let (bounds_l, bounds_t, bounds_r, bounds_b) = if let Some(r) = anchor_rect
        && r.width > 120
        && r.height > 120
    {
        (r.x, r.y, r.x + r.width, r.y + r.height)
    } else {
        let (sw, sh) = screen_dims;
        let cx = if sw > 0 { sw / 2 } else { 960 };
        let cy = if sh > 0 { sh / 2 } else { 540 };
        query_monitor_work_area(cx, cy)
    };
    let bw = (bounds_r - bounds_l).max(card_w);
    let bh = (bounds_b - bounds_t).max(card_h);
    let margin = 12;
    let x = bounds_l + ((bw - card_w) / 2).max(0);
    let y = bounds_t + ((bh - card_h) / 2).max(0);
    (
        x.clamp(bounds_l + margin, (bounds_r - card_w - margin).max(bounds_l)),
        y.clamp(bounds_t + margin, (bounds_b - card_h - margin).max(bounds_t)),
    )
}

pub fn render_cheat_sheet_pixmap(
    fonts: &mut HudFonts,
    scene: &CheatSheetScene,
    scale: f32,
) -> HudResult<Pixmap> {
    let s = scale.clamp(0.75, 2.2);
    let pad_x = (18.0 * s).round() as i32;
    let pad_y = (14.0 * s).round() as i32;

    let title_px = (15.5 * s).round().max(11.0);
    let hint_px = (11.5 * s).round().max(9.5);
    let hdr_px = (11.0 * s).round().max(9.0);
    let label_px = (12.5 * s).round().max(10.0);
    let pill_px = (11.5 * s).round().max(9.5);

    let title_style = TextStyle::new(title_px, FontWeightRole::Bold, TITLE_COLOR);
    let badge_style = TextStyle::new(hint_px, FontWeightRole::Semibold, ACCENT_GOLD);
    let hint_style = TextStyle::new(hint_px, FontWeightRole::Regular, MUTED_COLOR);
    let hdr_style = TextStyle::new(hdr_px, FontWeightRole::Bold, MUTED_COLOR);
    let row_label_style = TextStyle::new(label_px, FontWeightRole::Semibold, TITLE_COLOR);

    let kb_colors = if !scene.prefer_controller {
        (KB_FILL_ACTIVE, KB_BORDER_ACTIVE, KB_TEXT_ACTIVE)
    } else {
        (KB_FILL_DIM, KB_BORDER_DIM, KB_TEXT_DIM)
    };
    let pad_colors = if scene.prefer_controller {
        (PAD_FILL_ACTIVE, PAD_BORDER_ACTIVE, PAD_TEXT_ACTIVE)
    } else {
        (PAD_FILL_DIM, PAD_BORDER_DIM, PAD_TEXT_DIM)
    };
    let kb_pill_style = TextStyle::new(pill_px, FontWeightRole::Bold, kb_colors.2);
    let pad_pill_style = TextStyle::new(pill_px, FontWeightRole::Bold, pad_colors.2);
    let empty_pill_style = TextStyle::new(pill_px, FontWeightRole::Regular, MUTED_COLOR);

    let action_col_w = (225.0 * s).round() as i32;
    let kb_col_w = (122.0 * s).round() as i32;
    let pad_col_w = if scene.show_controller_col {
        (132.0 * s).round() as i32
    } else {
        0
    };
    let col_gap = (12.0 * s).round() as i32;

    let two_col_mode = scene.rows.len() > 10;
    let single_block_w = action_col_w
        + col_gap
        + kb_col_w
        + if scene.show_controller_col {
            col_gap + pad_col_w
        } else {
            0
        };
    let block_gap = (24.0 * s).round() as i32;
    let inner_w = if two_col_mode {
        single_block_w * 2 + block_gap
    } else {
        single_block_w
    };

    let header_h = (34.0 * s).round() as i32;
    let col_hdr_h = (22.0 * s).round() as i32;
    let row_h = (26.0 * s).round() as i32;
    let footer_h = (24.0 * s).round() as i32;

    let rows_per_col = if two_col_mode {
        scene.rows.len().div_ceil(2)
    } else {
        scene.rows.len().max(1)
    };

    let card_w = (inner_w + pad_x * 2).max((360.0 * s).round() as i32);
    let card_h = pad_y
        + header_h
        + (6.0 * s).round() as i32
        + col_hdr_h
        + (rows_per_col as i32) * row_h
        + (10.0 * s).round() as i32
        + footer_h
        + pad_y;

    let mut pixmap = Pixmap::new(card_w as u32, card_h as u32)
        .ok_or_else(|| HudError::Render(format!("failed to allocate cheat sheet {card_w}x{card_h}")))?;

    let radius = (14.0 * s).round();
    let card_path = build_rounded_rect_path(
        0.75,
        0.75,
        (card_w as f32) - 1.5,
        (card_h as f32) - 1.5,
        radius,
    )
    .ok_or_else(|| HudError::Render("failed to build cheat sheet rounded rect".into()))?;

    let mut fill_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    fill_paint.set_color_rgba8(CARD_FILL[0], CARD_FILL[1], CARD_FILL[2], CARD_FILL[3]);
    pixmap.fill_path(&card_path, &fill_paint, FillRule::Winding, Transform::identity(), None);

    let mut border_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    border_paint.set_color_rgba8(CARD_BORDER[0], CARD_BORDER[1], CARD_BORDER[2], CARD_BORDER[3]);
    pixmap.stroke_path(
        &card_path,
        &border_paint,
        &Stroke {
            width: (1.5 * s).max(1.0),
            ..Default::default()
        },
        Transform::identity(),
        None,
    );

    let header_title = fonts.truncate_line(
        if scene.title.trim().is_empty() {
            "Active Bindings"
        } else {
            scene.title.trim()
        },
        title_style,
        (inner_w as f32) * 0.55,
    );
    let star_r = (4.5 * s).max(3.0);
    let star_cx = (pad_x as f32) + star_r + 1.0;
    let star_cy = (pad_y as f32) + (header_h as f32) * 0.44;
    let mut accent_paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    accent_paint.set_color_rgba8(ACCENT_GOLD[0], ACCENT_GOLD[1], ACCENT_GOLD[2], ACCENT_GOLD[3]);
    let mut dp = PathBuilder::new();
    dp.move_to(star_cx, star_cy - star_r);
    dp.line_to(star_cx + star_r, star_cy);
    dp.line_to(star_cx, star_cy + star_r);
    dp.line_to(star_cx - star_r, star_cy);
    dp.close();
    if let Some(dpath) = dp.finish() {
        pixmap.fill_path(&dpath, &accent_paint, FillRule::Winding, Transform::identity(), None);
    }

    let title_x = star_cx + star_r + (9.0 * s);
    let mut pm_mut = pixmap.as_mut();
    fonts.draw_text(
        &mut pm_mut,
        &header_title,
        title_x,
        (pad_y as f32) + (5.0 * s),
        Some((inner_w as f32) * 0.55),
        TextAlign::Left,
        Wrap::None,
        Ellipsize::None,
        title_style,
        TextEffect::None,
    );

    if !scene.device_badge.trim().is_empty() {
        let bm = fonts.measure_text(
            scene.device_badge.trim(),
            badge_style,
            None,
            Wrap::None,
            Ellipsize::None,
        );
        let bw = bm.width.ceil() + (16.0 * s);
        let bh = (21.0 * s).round();
        let bx = (card_w - pad_x) as f32 - bw;
        let by = (pad_y as f32) + (5.0 * s);
        if let Some(bpath) = build_rounded_rect_path(bx, by, bw, bh, bh * 0.5) {
            let mut bfill = Paint {
                anti_alias: true,
                ..Default::default()
            };
            bfill.set_color_rgba8(232, 194, 122, 32);
            pixmap.fill_path(&bpath, &bfill, FillRule::Winding, Transform::identity(), None);
            let mut bstroke = Paint {
                anti_alias: true,
                ..Default::default()
            };
            bstroke.set_color_rgba8(232, 194, 122, 130);
            pixmap.stroke_path(
                &bpath,
                &bstroke,
                &Stroke {
                    width: 1.0,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            );
        }
        let mut pm_mut = pixmap.as_mut();
        fonts.draw_text(
            &mut pm_mut,
            scene.device_badge.trim(),
            bx + (8.0 * s),
            by + (2.5 * s),
            Some(bw - (12.0 * s)),
            TextAlign::Left,
            Wrap::None,
            Ellipsize::None,
            badge_style,
            TextEffect::None,
        );
    }

    let rule_y = (pad_y + header_h) as f32;
    let mut rule_pb = PathBuilder::new();
    rule_pb.move_to(pad_x as f32, rule_y);
    rule_pb.line_to((card_w - pad_x) as f32, rule_y);
    if let Some(rpath) = rule_pb.finish() {
        let mut rpaint = Paint::default();
        rpaint.set_color_rgba8(HEADER_RULE[0], HEADER_RULE[1], HEADER_RULE[2], HEADER_RULE[3]);
        pixmap.stroke_path(
            &rpath,
            &rpaint,
            &Stroke {
                width: 1.0,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
    }

    let col_hdr_y = pad_y + header_h + (6.0 * s).round() as i32;
    let num_blocks = if two_col_mode { 2 } else { 1 };
    for b in 0..num_blocks {
        let bx = pad_x + b * (single_block_w + block_gap);
        let kb_x = bx + action_col_w + col_gap;
        let pad_x_col = kb_x + kb_col_w + col_gap;
        let mut pm_mut = pixmap.as_mut();
        fonts.draw_text(
            &mut pm_mut,
            &scene.col_action,
            bx as f32 + (4.0 * s),
            col_hdr_y as f32,
            Some(action_col_w as f32),
            TextAlign::Left,
            Wrap::None,
            Ellipsize::None,
            hdr_style,
            TextEffect::None,
        );
        fonts.draw_text(
            &mut pm_mut,
            &scene.col_kb,
            kb_x as f32,
            col_hdr_y as f32,
            Some(kb_col_w as f32),
            TextAlign::Center,
            Wrap::None,
            Ellipsize::None,
            hdr_style,
            TextEffect::None,
        );
        if scene.show_controller_col {
            fonts.draw_text(
                &mut pm_mut,
                &scene.col_pad,
                pad_x_col as f32,
                col_hdr_y as f32,
                Some(pad_col_w as f32),
                TextAlign::Center,
                Wrap::None,
                Ellipsize::None,
                hdr_style,
                TextEffect::None,
            );
        }
    }

    let rows_top = col_hdr_y + col_hdr_h;
    for (idx, row) in scene.rows.iter().enumerate() {
        let col_idx = if two_col_mode { idx / rows_per_col } else { 0 };
        let row_in_col = if two_col_mode { idx % rows_per_col } else { idx };
        let bx = pad_x + (col_idx as i32) * (single_block_w + block_gap);
        let ry = rows_top + (row_in_col as i32) * row_h;

        if row_in_col % 2 == 0
            && let Some(rpath) = build_rounded_rect_path(
                bx as f32,
                ry as f32,
                single_block_w as f32,
                (row_h - 2) as f32,
                (5.0 * s).round(),
            )
        {
            let mut sp = Paint::default();
            sp.set_color_rgba8(ROW_STRIPE[0], ROW_STRIPE[1], ROW_STRIPE[2], ROW_STRIPE[3]);
            pixmap.fill_path(&rpath, &sp, FillRule::Winding, Transform::identity(), None);
        }

        let clean_label = fonts.truncate_line(
            &row.label,
            row_label_style,
            (action_col_w as f32) - (8.0 * s),
        );
        let mut pm_mut = pixmap.as_mut();
        fonts.draw_text(
            &mut pm_mut,
            &clean_label,
            bx as f32 + (6.0 * s),
            ry as f32 + (4.5 * s),
            Some((action_col_w as f32) - (8.0 * s)),
            TextAlign::Left,
            Wrap::None,
            Ellipsize::None,
            row_label_style,
            TextEffect::None,
        );

        let kb_x = bx + action_col_w + col_gap;
        draw_binding_pill(
            &mut pixmap,
            fonts,
            kb_x as f32,
            ry as f32 + (2.0 * s),
            kb_col_w as f32,
            (row_h as f32) - (6.0 * s),
            &row.kb_combo,
            kb_pill_style,
            empty_pill_style,
            kb_colors.0,
            kb_colors.1,
            s,
        );

        if scene.show_controller_col {
            let pad_x_col = kb_x + kb_col_w + col_gap;
            draw_binding_pill(
                &mut pixmap,
                fonts,
                pad_x_col as f32,
                ry as f32 + (2.0 * s),
                pad_col_w as f32,
                (row_h as f32) - (6.0 * s),
                &row.pad_combo,
                pad_pill_style,
                empty_pill_style,
                pad_colors.0,
                pad_colors.1,
                s,
            );
        }
    }

    if !scene.close_hint.trim().is_empty() {
        let fy = (card_h - pad_y - footer_h) as f32 + (4.0 * s);
        let hint_text = fonts.truncate_line(scene.close_hint.trim(), hint_style, inner_w as f32);
        let mut pm_mut = pixmap.as_mut();
        fonts.draw_text(
            &mut pm_mut,
            &hint_text,
            pad_x as f32,
            fy,
            Some(inner_w as f32),
            TextAlign::Center,
            Wrap::None,
            Ellipsize::None,
            hint_style,
            TextEffect::None,
        );
    }

    Ok(pixmap)
}

#[allow(clippy::too_many_arguments)]
fn draw_binding_pill(
    pixmap: &mut Pixmap,
    fonts: &mut HudFonts,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    combo: &str,
    active_style: TextStyle,
    empty_style: TextStyle,
    fill: [u8; 4],
    border: [u8; 4],
    s: f32,
) {
    let trimmed = combo.trim();
    if trimmed.is_empty() {
        let mut pm_mut = pixmap.as_mut();
        fonts.draw_text(
            &mut pm_mut,
            "—",
            x,
            y + (2.5 * s),
            Some(w),
            TextAlign::Center,
            Wrap::None,
            Ellipsize::None,
            empty_style,
            TextEffect::None,
        );
        return;
    }

    if let Some(ppath) = build_rounded_rect_path(x, y, w, h, (6.0 * s).round()) {
        let mut fp = Paint {
            anti_alias: true,
            ..Default::default()
        };
        fp.set_color_rgba8(fill[0], fill[1], fill[2], fill[3]);
        pixmap.fill_path(&ppath, &fp, FillRule::Winding, Transform::identity(), None);
        let mut bp = Paint {
            anti_alias: true,
            ..Default::default()
        };
        bp.set_color_rgba8(border[0], border[1], border[2], border[3]);
        pixmap.stroke_path(
            &ppath,
            &bp,
            &Stroke {
                width: 1.0,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
    }
    let text = fonts.truncate_line(trimmed, active_style, (w - 8.0 * s).max(16.0));
    let mut pm_mut = pixmap.as_mut();
    fonts.draw_text(
        &mut pm_mut,
        &text,
        x + (4.0 * s),
        y + (2.0 * s),
        Some((w - 8.0 * s).max(16.0)),
        TextAlign::Center,
        Wrap::None,
        Ellipsize::None,
        active_style,
        TextEffect::None,
    );
}

struct CheatSheetHandler {
    scene: Arc<Mutex<Option<CheatSheetScene>>>,
    fonts: HudFonts,
}

impl CheatSheetHandler {
    fn handle_show(&mut self, ctx: &mut LayeredWindowCtx<'_>) {
        let scene_opt = {
            let guard = self.scene.lock().expect("cheat sheet scene lock poisoned");
            guard.clone()
        };
        let Some(scene) = scene_opt else {
            return;
        };
        let (sw, sh) = WindowFinder::get_screen_dimensions();
        let screen_dims = (if sw > 0 { sw } else { 1920 }, if sh > 0 { sh } else { 1080 });
        let scale = compute_cheat_sheet_scale(scene.anchor_rect, screen_dims.1);
        let Ok(pm) = render_cheat_sheet_pixmap(&mut self.fonts, &scene, scale) else {
            return;
        };
        let cw = pm.width() as i32;
        let ch = pm.height() as i32;
        let (x, y) = compute_cheat_sheet_position(cw, ch, scene.anchor_rect, screen_dims);
        let _ = ctx.present_premultiplied_rgba(x, y, cw, ch, pm.data(), 255, false);
    }
}

impl LayeredHandler for CheatSheetHandler {
    fn on_app_message(
        &mut self,
        ctx: &mut LayeredWindowCtx<'_>,
        msg: u32,
        _wparam: usize,
        _lparam: isize,
    ) -> Option<isize> {
        if msg == WM_APP_CHEAT_SHOW {
            self.handle_show(ctx);
            Some(0)
        } else if msg == WM_APP_CHEAT_HIDE {
            ctx.hide();
            Some(0)
        } else {
            None
        }
    }
}

/// Thread-safe Win32 layered overlay controller for the quick-toggle Binding Cheat Sheet.
pub struct HudCheatSheetOverlay {
    host: LayeredWindowHost,
    scene: Arc<Mutex<Option<CheatSheetScene>>>,
    visible: AtomicBool,
}

impl HudCheatSheetOverlay {
    pub fn new() -> Self {
        Self::new_with_offset((0, 0))
    }

    pub fn new_with_offset(screen_offset: (i32, i32)) -> Self {
        let host = LayeredWindowHost::new(LayeredWindowConfig {
            class_prefix: "GHCheatSheet",
            window_title: "GenshinHelperCheatSheet",
            screen_offset,
            ..LayeredWindowConfig::default()
        });
        Self {
            host,
            scene: Arc::new(Mutex::new(None)),
            visible: AtomicBool::new(false),
        }
    }

    pub fn show(&self, scene: CheatSheetScene) -> bool {
        let scene_clone = Arc::clone(&self.scene);
        if self
            .host
            .ensure_started(move || CheatSheetHandler {
                scene: scene_clone,
                fonts: HudFonts::new(),
            })
            .is_none()
        {
            return false;
        }
        {
            let mut guard = self.scene.lock().expect("cheat sheet scene lock poisoned");
            *guard = Some(scene);
        }
        self.visible.store(true, Ordering::Release);
        let _ = self.host.post_message(WM_APP_CHEAT_SHOW, 0, 0);
        true
    }

    pub fn hide(&self) -> bool {
        self.visible.store(false, Ordering::Release);
        if self.host.is_thread_running() {
            let _ = self.host.post_message(WM_APP_CHEAT_HIDE, 0, 0);
        }
        true
    }

    pub fn toggle(&self, scene: CheatSheetScene) -> bool {
        if self.is_visible() {
            self.hide();
            false
        } else {
            self.show(scene);
            true
        }
    }

    pub fn update_if_visible(&self, scene: CheatSheetScene) -> bool {
        if !self.is_visible() {
            return false;
        }
        self.show(scene)
    }

    pub fn set_capture_visible(&self, capture_visible: bool) -> bool {
        self.host.set_capture_visible(capture_visible)
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Acquire) || self.host.is_visible()
    }

    pub fn raw_hwnd(&self) -> Option<isize> {
        self.host.raw_hwnd()
    }

    pub fn close(&self) {
        self.visible.store(false, Ordering::Release);
        self.host.close();
    }
}

impl Default for HudCheatSheetOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HudCheatSheetOverlay {
    fn drop(&mut self) {
        self.host.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_scene(show_controller_col: bool) -> CheatSheetScene {
        let rows = [
            ("nav_mark", "Mark Pin", "Alt+F", "R3 + X"),
            ("nav_undo", "Undo Mark", "Alt+T", "R3 + B"),
            ("nav_next", "Next / Lock Pin", "Alt+E", "R3 + RB"),
            ("nav_guide", "Toggle Spot Guide", "Alt+H", "R3 + Y"),
            ("nav_guide_next", "Next Tip", "Alt+N", "R3 + A"),
            ("nav_toggle", "Toggle Mini-HUD", "Alt+X", "L3 + LB"),
            ("radar_toggle", "Toggle Radar", "Alt+`", "L3 + RB"),
            ("nav_unlock", "Cancel Lock", "Alt+F2", "R3 + L3"),
            ("nav_layout", "Edit Layout", "Alt+F3", ""),
            ("route_prev", "Previous Section", "Alt+F5", "R3 + D-Left"),
            ("route_next", "Next Section", "Alt+F6", "R3 + D-Right"),
            ("open_gui", "Control Center", "Alt+F8", ""),
            ("cheat_sheet", "Binding Cheat Sheet", "Alt+K", ""),
        ]
        .into_iter()
        .map(|(a, l, k, p)| CheatSheetRow {
            action: a.to_owned(),
            label: l.to_owned(),
            kb_combo: k.to_owned(),
            pad_combo: p.to_owned(),
        })
        .collect();

        CheatSheetScene {
            title: "Active Bindings".to_owned(),
            close_hint: "Press Alt+K to close".to_owned(),
            col_action: "Action".to_owned(),
            col_kb: "Keyboard".to_owned(),
            col_pad: "Controller".to_owned(),
            device_badge: if show_controller_col {
                "Controller".to_owned()
            } else {
                "Keyboard".to_owned()
            },
            prefer_controller: show_controller_col,
            show_controller_col,
            rows,
            anchor_rect: Some(RectI32 {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            }),
        }
    }

    #[test]
    fn renders_both_keyboard_only_and_dual_column_cards() {
        let mut fonts = HudFonts::new();
        for show_pad in [false, true] {
            let scene = sample_scene(show_pad);
            let pm = render_cheat_sheet_pixmap(&mut fonts, &scene, 1.0)
                .expect("render cheat sheet pixmap");
            assert!(pm.width() > 360 && pm.width() < 1600);
            assert!(pm.height() > 200 && pm.height() < 900);
            assert!(pm.data().iter().any(|&b| b != 0));
        }
    }

    #[test]
    fn position_clamps_inside_anchor_viewport() {
        let anchor = Some(RectI32 {
            x: 100,
            y: 50,
            width: 1280,
            height: 720,
        });
        let (x, y) = compute_cheat_sheet_position(600, 340, anchor, (1920, 1080));
        assert!(x >= 112 && x + 600 <= 1380);
        assert!(y >= 62 && y + 340 <= 770);
    }

    #[test]
    fn offscreen_overlay_toggles_and_cleans_up() {
        let ov = HudCheatSheetOverlay::new_with_offset(crate::layered::OFFSCREEN_TEST_OFFSET);
        assert!(!ov.is_visible());
        assert!(ov.toggle(sample_scene(false)));
        assert!(ov.is_visible());
        assert!(!ov.toggle(sample_scene(false)));
        assert!(!ov.is_visible());
        ov.close();
    }
}
