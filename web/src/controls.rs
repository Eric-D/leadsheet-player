//! Hand-painted controls in the style of Android (Material 3): title bar, view
//! navigation and transport bar. Large targets, with drawn icons (the bundled
//! font lacks most media symbols).

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

const DOWNBEAT: Color32 = Color32::from_rgb(228, 72, 55);
const ROUND: f32 = 16.0;

/// Material colour roles.
#[derive(Clone, Copy)]
pub struct Palette {
    pub surface: Color32,
    /// Navigation and transport bars.
    pub bar: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Main action (play).
    pub primary: Color32,
    pub on_primary: Color32,
    /// Selected destination.
    pub container: Color32,
    pub on_container: Color32,
    /// Other buttons, and the empty part of the sliders.
    pub tonal: Color32,
}

pub const DARK: Palette = Palette {
    surface: Color32::from_rgb(18, 19, 22),
    bar: Color32::from_rgb(30, 31, 37),
    text: Color32::from_rgb(227, 226, 233),
    muted: Color32::from_rgb(195, 198, 208),
    primary: Color32::from_rgb(173, 198, 255),
    on_primary: Color32::from_rgb(11, 47, 99),
    container: Color32::from_rgb(43, 70, 120),
    on_container: Color32::from_rgb(216, 226, 255),
    tonal: Color32::from_rgb(63, 71, 89),
};

pub const LIGHT: Palette = Palette {
    surface: Color32::from_rgb(250, 249, 255),
    bar: Color32::from_rgb(236, 237, 245),
    text: Color32::from_rgb(26, 27, 32),
    muted: Color32::from_rgb(68, 71, 79),
    primary: Color32::from_rgb(65, 94, 145),
    on_primary: Color32::WHITE,
    container: Color32::from_rgb(205, 219, 253),
    on_container: Color32::from_rgb(0, 27, 62),
    tonal: Color32::from_rgb(211, 218, 237),
};

pub fn palette(ctx: &egui::Context) -> Palette {
    if ctx.style().visuals.dark_mode { DARK } else { LIGHT }
}

/// Background of the bars.
pub fn bar_frame(ctx: &egui::Context, margin: egui::Margin) -> egui::Frame {
    egui::Frame::none().fill(palette(ctx).bar).inner_margin(margin)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Menu,
    Play,
    Pause,
    Start,
    Minus,
    Plus,
    Mixer,
    Chart,
    Staff,
    Tab,
    Fingers,
    Back,
    More,
    Expand,
    Shrink,
    Game,
}

fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
}

fn draw_icon(ui: &Ui, icon: Icon, c: egui::Pos2, s: f32, col: Color32) {
    let p = ui.painter();
    let line = |a: Vec2, b: Vec2| p.line_segment([c + a * s, c + b * s], Stroke::new(s * 0.22, col));
    match icon {
        Icon::Menu => {
            for y in [-0.6, 0.0, 0.6] {
                line(vec2(-0.85, y), vec2(0.85, y));
            }
        }
        Icon::Play => {
            let pts = [vec2(-0.7, -1.0), vec2(1.0, 0.0), vec2(-0.7, 1.0)].map(|v| c + v * s);
            p.add(Shape::convex_polygon(pts.to_vec(), col, Stroke::NONE));
        }
        Icon::Pause => {
            for x in [-0.5, 0.5] {
                p.rect_filled(Rect::from_center_size(c + vec2(x, 0.0) * s, vec2(0.5, 1.9) * s), 1.0, col);
            }
        }
        Icon::Start => {
            p.rect_filled(Rect::from_center_size(c + vec2(-0.75, 0.0) * s, vec2(0.28, 1.7) * s), 0.0, col);
            let pts = [vec2(0.9, -0.85), vec2(0.9, 0.85), vec2(-0.5, 0.0)].map(|v| c + v * s);
            p.add(Shape::convex_polygon(pts.to_vec(), col, Stroke::NONE));
        }
        Icon::Game => {
            // Notes coming to the line.
            line(vec2(-0.75, -0.95), vec2(-0.75, 0.95));
            for (x, y) in [(-0.1, -0.6), (0.75, 0.0), (0.2, 0.6)] {
                p.circle_filled(c + vec2(x, y) * s, s * 0.27, col);
            }
        }
        Icon::Expand | Icon::Shrink => {
            // Four corners, pointing out or in.
            let (corner, arm) = if matches!(icon, Icon::Expand) { (0.85, -0.55) } else { (0.3, 0.55) };
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let v = vec2(x, y) * corner;
                line(v, v + vec2(x * arm, 0.0));
                line(v, v + vec2(0.0, y * arm));
            }
        }
        Icon::Back => {
            line(vec2(-0.9, 0.0), vec2(0.9, 0.0));
            line(vec2(-0.9, 0.0), vec2(-0.1, -0.8));
            line(vec2(-0.9, 0.0), vec2(-0.1, 0.8));
        }
        Icon::More => {
            for y in [-0.7, 0.0, 0.7] {
                p.circle_filled(c + vec2(0.0, y) * s, s * 0.2, col);
            }
        }
        Icon::Minus => {
            line(vec2(-0.75, 0.0), vec2(0.75, 0.0));
        }
        Icon::Plus => {
            line(vec2(-0.75, 0.0), vec2(0.75, 0.0));
            line(vec2(0.0, -0.75), vec2(0.0, 0.75));
        }
        Icon::Chart => {
            for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                let r = Rect::from_center_size(c + vec2(x, y) * s, Vec2::splat(0.66 * s));
                p.rect_stroke(r, 1.0, Stroke::new(s * 0.17, col));
            }
        }
        Icon::Staff => {
            for x in [-0.55, 0.65] {
                p.circle_filled(c + vec2(x - 0.12, 0.7) * s, s * 0.3, col);
                line(vec2(x + 0.1, 0.7), vec2(x + 0.1, -0.8));
            }
            line(vec2(-0.45, -0.8), vec2(0.75, -0.8));
        }
        Icon::Tab => {
            // A fret number sitting on its string.
            let thin = |a: Vec2, b: Vec2| p.line_segment([c + a * s, c + b * s], Stroke::new(s * 0.14, col));
            for y in [-0.85, 0.85] {
                thin(vec2(-1.1, y), vec2(1.1, y));
            }
            thin(vec2(-1.1, 0.0), vec2(-0.5, 0.0));
            thin(vec2(0.5, 0.0), vec2(1.1, 0.0));
            p.text(c, Align2::CENTER_CENTER, "3", FontId::proportional(s * 1.6), col);
        }
        Icon::Fingers => {
            let thin = Stroke::new(s * 0.13, col);
            for x in [-0.75, -0.25, 0.25, 0.75] {
                p.line_segment([c + vec2(x, -0.9) * s, c + vec2(x, 0.9) * s], thin);
            }
            for y in [-0.9, 0.0, 0.9] {
                p.line_segment([c + vec2(-0.75, y) * s, c + vec2(0.75, y) * s], thin);
            }
            p.circle_filled(c + vec2(-0.25, -0.45) * s, s * 0.28, col);
        }
        Icon::Mixer => {
            for (y, x) in [(-0.65, 0.35), (0.0, -0.4), (0.65, 0.15)] {
                line(vec2(-0.95, y), vec2(0.95, y));
                p.circle_filled(c + vec2(x, y) * s, s * 0.27, col);
            }
        }
    }
}

/// How much a button stands out.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    /// No background.
    Plain,
    Tonal,
    Primary,
}

pub fn icon_button(ui: &mut Ui, size: Vec2, icon: Icon, look: Look) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let c = palette(ui.ctx());
    let (bg, fg) = match look {
        Look::Plain => (Color32::TRANSPARENT, c.text),
        Look::Tonal => (c.tonal, c.text),
        Look::Primary => (c.primary, c.on_primary),
    };
    let dim = if resp.is_pointer_button_down_on() {
        0.7
    } else if resp.hovered() {
        0.88
    } else {
        1.0
    };
    ui.painter().rect_filled(rect, ROUND, bg.gamma_multiply(dim));
    let fg = if ui.is_enabled() { fg } else { fg.gamma_multiply(0.4) };
    draw_icon(ui, icon, rect.center(), size.y * 0.18, fg);
    resp
}

/// Navigation destination: icon in a pill (filled when selected) over a label.
/// Without room for the label, `label` only serves as the tooltip.
pub fn destination(ui: &mut Ui, size: Vec2, icon: Icon, label: &str, selected: bool, show_label: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let c = palette(ui.ctx());
    let block_h = if show_label { 52.0 } else { 32.0 };
    let top = rect.center().y - block_h / 2.0;
    let pill = Rect::from_center_size(pos2(rect.center().x, top + 16.0), vec2(60.0_f32.min(size.x), 32.0));
    if selected {
        ui.painter().rect_filled(pill, 16.0, c.container);
    } else if resp.hovered() {
        ui.painter().rect_filled(pill, 16.0, c.tonal.gamma_multiply(0.5));
    }
    draw_icon(ui, icon, pill.center(), 9.5, if selected { c.on_container } else { c.muted });
    if show_label {
        let col = if selected { c.text } else { c.muted };
        ui.painter().text(pos2(rect.center().x, top + 44.0), Align2::CENTER_CENTER, label, FontId::proportional(13.0), col);
    }
    if show_label { resp.clicked() } else { resp.on_hover_text(label).clicked() }
}

/// Two-line value (tempo % over BPM) that can be tapped.
pub fn value_button(ui: &mut Ui, size: Vec2, value: &str, unit: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let pal = palette(ui.ctx());
    let c = rect.center();
    ui.painter().text(c - vec2(0.0, size.y * 0.13), Align2::CENTER_CENTER, value, FontId::proportional(size.y * 0.36), pal.text);
    ui.painter().text(c + vec2(0.0, size.y * 0.24), Align2::CENTER_CENTER, unit, FontId::proportional(size.y * 0.23), pal.muted);
    resp
}

/// The beats of the bar; the current one is lit, in red on the downbeat.
pub fn beats(ui: &mut Ui, d: f32, count: u32, current: u32, playing: bool) {
    let gap = d * 0.2;
    let w = count as f32 * (d + gap) - gap;
    let (rect, _) = ui.allocate_exact_size(vec2(w, d), Sense::hover());
    let pal = palette(ui.ctx());
    for i in 0..count {
        let c = pos2(rect.left() + d / 2.0 + i as f32 * (d + gap), rect.center().y);
        let (fill, ink) = match (playing && i == current, i) {
            (true, 0) => (DOWNBEAT, Color32::WHITE),
            (true, _) => (pal.primary, pal.on_primary),
            _ => (pal.tonal.gamma_multiply(0.6), pal.muted),
        };
        ui.painter().circle_filled(c, d / 2.0, fill);
        ui.painter().text(c, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(d * 0.52), ink);
    }
}

/// Title over a smaller line, each cut with « … » to stay within the space left.
pub fn title_block(ui: &mut Ui, height: f32, title: &str, meta: &str) {
    let w = ui.available_width().max(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let pal = palette(ui.ctx());
    let one_line = |text: &str, size: f32, col: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), col);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w);
        ui.painter().layout_job(job)
    };
    let a = one_line(title, height * 0.42, pal.text);
    let b = one_line(meta, (height * 0.25).max(12.0), pal.muted);
    let top = rect.center().y - (a.size().y + b.size().y) / 2.0;
    let below = top + a.size().y;
    ui.painter().galley(pos2(rect.left(), top), a, pal.text);
    ui.painter().galley(pos2(rect.left(), below), b, pal.muted);
}

/// Material slider: filled part, vertical handle, rest of the track.
fn track(ui: &Ui, bar: Rect, frac: f32, handle_h: f32) {
    const GAP: f32 = 6.0; // on each side of the handle
    let c = palette(ui.ctx());
    let x = bar.left() + frac.clamp(0.0, 1.0) * bar.width();
    let r = bar.height() / 2.0;
    let p = ui.painter();
    if x - GAP > bar.left() {
        p.rect_filled(Rect::from_min_max(bar.min, pos2(x - GAP, bar.bottom())), r, c.primary);
    }
    if x + GAP < bar.right() {
        p.rect_filled(Rect::from_min_max(pos2(x + GAP, bar.top()), bar.max), r, c.tonal);
    }
    p.rect_filled(Rect::from_center_size(pos2(x, bar.center().y), vec2(4.0, handle_h)), 2.0, c.primary);
}

/// Position in the song, with elapsed and total time. Tap or drag to move;
/// returns the chosen fraction once the finger is lifted.
pub fn progress(ui: &mut Ui, frac: f32, elapsed: &str, total: &str) -> Option<f32> {
    let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click_and_drag());
    let font = FontId::proportional(14.0);
    let pal = palette(ui.ctx());
    let col = pal.muted;
    let label_w = text_width(ui, total, &font).max(text_width(ui, elapsed, &font)) + 10.0;
    let p = ui.painter();
    p.text(area.left_center(), Align2::LEFT_CENTER, elapsed, font.clone(), col);
    p.text(area.right_center(), Align2::RIGHT_CENTER, total, font, col);
    let bar = Rect::from_center_size(area.center(), vec2(area.width() - 2.0 * label_w, 6.0));
    let under = resp.interact_pointer_pos().map(|q| ((q.x - bar.left()) / bar.width()).clamp(0.0, 1.0));
    let shown = under.unwrap_or(frac).clamp(0.0, 1.0);
    track(ui, bar, shown, 20.0);
    if resp.clicked() || resp.drag_stopped() {
        under
    } else {
        None
    }
}

/// Volume on a dB scale (same range as the track sliders) over the space left,
/// as tall as a finger needs. `v` is the linear gain; true if it changed.
pub fn volume(ui: &mut Ui, height: f32, v: &mut f32) -> bool {
    const FLOOR: f32 = -48.0; // mute
    const CEIL: f32 = 12.0;
    let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let col = palette(ui.ctx()).muted;
    // Speaker.
    let c = pos2(area.left() + 14.0, area.center().y);
    let p = ui.painter();
    p.rect_filled(Rect::from_center_size(c - vec2(6.0, 0.0), vec2(5.0, 8.0)), 0.0, col);
    let cone = [vec2(-4.0, -4.0), vec2(3.0, -9.0), vec2(3.0, 9.0), vec2(-4.0, 4.0)].map(|d| c + d);
    p.add(Shape::convex_polygon(cone.to_vec(), col, Stroke::NONE));
    let wave = [vec2(7.0, -5.0), vec2(9.0, 0.0), vec2(7.0, 5.0)].map(|d| c + d);
    p.add(Shape::line(wave.to_vec(), Stroke::new(2.0_f32, col)));

    let (x0, x1) = (area.left() + 38.0, area.right() - 4.0);
    let mut changed = false;
    if let Some(q) = resp.interact_pointer_pos() {
        let f = ((q.x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
        let db = FLOOR + f * (CEIL - FLOOR);
        let new = if f <= 0.0 { 0.0 } else { 10f32.powf(db / 20.0) };
        changed = new != *v;
        *v = new;
    }
    let db = if *v <= 0.0001 { FLOOR } else { (20.0 * v.log10()).clamp(FLOOR, CEIL) };
    let bar = Rect::from_min_max(pos2(x0, area.center().y - 7.0), pos2(x1, area.center().y + 7.0));
    track(ui, bar, (db - FLOOR) / (CEIL - FLOOR), 32.0_f32.min(height));
    if resp.dragged() {
        resp.show_tooltip_text(if db <= FLOOR { "muet".to_owned() } else { format!("{db:+.0} dB") });
    }
    changed
}

/// Labelled button: filled when it is the main action of the screen.
pub fn text_button(ui: &mut Ui, height: f32, text: &str, primary: bool) -> Response {
    let c = palette(ui.ctx());
    let (bg, fg) = if primary { (c.primary, c.on_primary) } else { (c.tonal, c.text) };
    let label = egui::RichText::new(text).color(fg).size(15.0);
    ui.add(egui::Button::new(label).fill(bg).rounding(height / 2.0).min_size(vec2(0.0, height)))
}

/// Song of the library: the whole row opens it. `right` is kept free for the
/// caller's own button. Returns the row and whether it was tapped.
pub fn song_row(ui: &mut Ui, title: &str, meta: &str, current: bool, right: f32) -> (Rect, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
    let c = palette(ui.ctx());
    let bg = if current {
        c.container
    } else if resp.hovered() {
        c.tonal
    } else {
        c.bar
    };
    ui.painter().rect_filled(rect, 14.0, bg);
    let (fg, sub) = if current { (c.on_container, c.on_container) } else { (c.text, c.muted) };
    let w = rect.width() - 32.0 - right;
    for (text, size, y, col) in [(title, 18.0, 11.0, fg), (meta, 13.0, 37.0, sub)] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), col);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
        let g = ui.painter().layout_job(job);
        ui.painter().galley(rect.min + vec2(16.0, y), g, col);
    }
    (rect, resp.clicked())
}
