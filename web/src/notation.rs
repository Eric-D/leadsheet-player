//! Custom rendering of the chord chart, melody staff notation, and guitar
//! tablature using egui's painter.

use leadsheet::{Song, Note, TICKS_PER_BAR};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

const INK: Color32 = Color32::from_rgb(30, 30, 35);
const PAPER: Color32 = Color32::from_rgb(236, 232, 214);
const ACCENT: Color32 = Color32::from_rgb(196, 60, 50);
const NOW: Color32 = Color32::from_rgb(255, 217, 90); // bar being played
const NOW_EDGE: Color32 = Color32::from_rgb(228, 72, 55);
const NEXT_EDGE: Color32 = Color32::from_rgb(60, 120, 230); // bar coming next

/// Standard guitar tuning, lowest string first (MIDI): E2 A2 D3 G3 B3 E4.
const STRINGS: [u8; 6] = [40, 45, 50, 55, 59, 64];

/// Bars to draw. A song with chords stops at the end of its form; without any
/// (MIDI melody), fall back on its length, within reason.
fn form_bars(song: &Song) -> u16 {
    let last = match song.chords.iter().map(|c| c.bar).max() {
        Some(b) => b.max(song.form_bars).max(song.chorus_end),
        None => song.bars.min(64),
    };
    // Round up to a multiple of 4 for a tidy grid.
    (((last as u32 + 3) / 4) * 4).max(4) as u16
}

/// BiaB-style chord chart: four bars per row, chord names placed at the beat
/// where they start (several per bar for syncopated songs). The current bar is
/// highlighted, the bar played next is outlined. The rows share `view_h` (the
/// visible height) so the chart is as large as the screen allows, and scroll
/// once they would get too small to read from a distance.
/// Clicking returns the tick to seek playback to.
pub fn chord_chart(
    ui: &mut Ui,
    song: &Song,
    current_bar: u16,
    next_bar: Option<u16>,
    view_h: f32,
    follow: bool,
) -> Option<u32> {
    let bars = form_bars(song);
    // Last bar that actually belongs to the chart; padding bars beyond it are
    // dimmed, like BiaB greys out the "off-chart" measures.
    let last_used = song.chords.iter().map(|c| c.bar).max().unwrap_or(bars);
    let mut active_cell: Option<Rect> = None;
    let cols = 4u16;
    let rows = (bars + cols - 1) / cols;
    let avail_w = ui.available_width().max(320.0);
    let cell_w = avail_w / cols as f32;
    let min_h = if ui.ctx().screen_rect().size().min_elem() < 600.0 { 64.0 } else { 96.0 };
    let cell_h = ((view_h - 4.0) / rows as f32).clamp(min_h, (cell_w * 1.2).clamp(min_h, 320.0));
    let k = (cell_h / 64.0).min(2.0); // scale of the small marks (64 = base design)
    let size = Vec2::new(avail_w, rows as f32 * cell_h);
    let (resp, painter) = ui.allocate_painter(size, Sense::click());
    let origin = resp.rect.min;

    // Bars are separate rounded cards, with a small gap between them.
    const ROUND: f32 = 5.0;
    let cell_of = |bar: u16| -> Rect {
        let col = (bar - 1) % cols;
        let row = (bar - 1) / cols;
        Rect::from_min_size(
            origin + Vec2::new(col as f32 * cell_w, row as f32 * cell_h),
            Vec2::new(cell_w, cell_h),
        )
        .shrink(2.0)
    };

    // Translate a click into the tick of the cell + beat it landed on.
    let mut clicked_tick = None;
    if resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let col = ((p.x - origin.x) / cell_w).floor() as i32;
            let row = ((p.y - origin.y) / cell_h).floor() as i32;
            if col >= 0 && col < cols as i32 && row >= 0 {
                let bar = (row * cols as i32 + col + 1) as u16;
                if bar >= 1 && bar <= bars {
                    // Horizontal position inside the cell selects the beat.
                    let frac = (((p.x - origin.x) - col as f32 * cell_w) / cell_w).clamp(0.0, 0.999);
                    let beat = (frac * 4.0).floor() as u32;
                    clicked_tick =
                        Some((bar as u32 - 1) * TICKS_PER_BAR as u32 + beat * (TICKS_PER_BAR as u32 / 4));
                }
            }
        }
    }

    const PART_A: Color32 = Color32::from_rgb(40, 80, 205); // substyle A (blue)
    const PART_B: Color32 = Color32::from_rgb(30, 140, 60); // substyle B (green)

    // Only tessellate rows inside the viewport — a long chart is many rows, and
    // painting the off-screen ones every frame is what was costing FPS.
    let clip = painter.clip_rect();
    for bar in 1..=bars {
        let cell = cell_of(bar);
        if bar == current_bar {
            active_cell = Some(cell); // tracked even off-screen (for auto-follow)
        }
        if cell.max.y < clip.min.y || cell.min.y > clip.max.y {
            continue;
        }
        let fill = if bar == current_bar {
            NOW
        } else if bar > last_used {
            Color32::from_gray(150) // off-chart / unused bar — dimmed like BiaB
        } else {
            PAPER
        };
        painter.rect_filled(cell, ROUND, fill);

        // Part marker (substyle A/B) as a coloured box with "<bar><a|b>".
        let part = song.part_markers.iter().find(|(b, _)| *b == bar).map(|(_, p)| *p);
        if let Some(p) = part {
            let (col_c, letter) = if p == 2 { (PART_B, "b") } else { (PART_A, "a") };
            let box_r = Rect::from_min_size(cell.min, Vec2::new(26.0, 16.0) * k);
            painter.rect_filled(box_r, ROUND, col_c);
            painter.text(
                box_r.center(),
                Align2::CENTER_CENTER,
                format!("{bar}{letter}"),
                FontId::proportional((11.0 * k).round()),
                Color32::WHITE,
            );
        } else {
            painter.text(
                cell.min + Vec2::new(7.0, 5.0),
                Align2::LEFT_TOP,
                bar.to_string(),
                FontId::proportional((11.0 * k).round()),
                Color32::from_rgb(150, 90, 150),
            );
        }
    }

    // Repeat structure: a begin sign at bar 1 and an end sign at the last bar
    // of the form, annotated with the chorus count (the form repeats N times).
    // (egui strokes a rect on its outside, so shrink by the full width.)
    let outline = |bar: u16, w: f32, color: Color32| {
        if bar >= 1 && bar <= bars {
            painter.rect_stroke(cell_of(bar).shrink(w), ROUND, Stroke::new(w, color));
        }
    };
    if let Some(n) = next_bar.filter(|&n| n != current_bar) {
        outline(n, 4.0, NEXT_EDGE);
    }
    outline(current_bar, 5.0, NOW_EDGE);

    let thick = Stroke::new(3.0 * k, ACCENT);
    let dot = |painter: &egui::Painter, p: Pos2| painter.circle_filled(p, 2.2 * k, ACCENT);
    // Begin: ‖:  at the first bar of the repeated chorus.
    let first = song.chorus_begin.clamp(1, bars);
    {
        let c = cell_of(first);
        painter.vline(c.min.x + 4.0 * k, c.min.y + 18.0 * k..=c.max.y - 6.0 * k, thick);
        dot(&painter, Pos2::new(c.min.x + 10.0 * k, c.center().y - 6.0 * k));
        dot(&painter, Pos2::new(c.min.x + 10.0 * k, c.center().y + 6.0 * k));
    }
    // End: :‖ ×N  at the last bar of the chorus.
    let last = song.chorus_end.clamp(first, bars);
    {
        let c = cell_of(last);
        painter.vline(c.max.x - 4.0 * k, c.min.y + 18.0 * k..=c.max.y - 6.0 * k, thick);
        dot(&painter, Pos2::new(c.max.x - 10.0 * k, c.center().y - 6.0 * k));
        dot(&painter, Pos2::new(c.max.x - 10.0 * k, c.center().y + 6.0 * k));
        if song.choruses > 1 {
            painter.text(
                Pos2::new(c.max.x - 8.0 * k, c.min.y + 2.0 * k),
                Align2::RIGHT_TOP,
                format!("×{}", song.choruses),
                FontId::proportional((14.0 * k).round()),
                ACCENT,
            );
        }
    }

    // Chord names at their beat position within the bar.
    let pad = 14.0 * k; // clears the repeat sign
    let beat_w = (cell_w - pad - 4.0) / 4.0;
    let text_of = |c: &leadsheet::Chord| format!("{}{}", c.text, ".".repeat(c.rest as usize));

    // A bar with a single chord from beat 1 — the usual case — centres it.
    let mut per_bar = vec![0u8; bars as usize + 1];
    for c in song.chords.iter().filter(|c| c.bar >= 1 && c.bar <= bars) {
        per_bar[c.bar as usize] = per_bar[c.bar as usize].saturating_add(1);
    }
    let centred = |c: &leadsheet::Chord| per_bar[c.bar as usize] == 1 && c.beat == 0;

    // One font size per bar: as large as the row allows, but small enough for
    // each name to fit before the next chord of the bar.
    let max_font = (cell_h * 0.5).min(140.0);
    let mut bar_font = vec![max_font; bars as usize + 1];
    for (i, c) in song.chords.iter().enumerate() {
        if c.bar < 1 || c.bar > bars {
            continue;
        }
        let cell = cell_of(c.bar);
        if cell.max.y < clip.min.y || cell.min.y > clip.max.y {
            continue; // off-screen row — skip
        }
        let end = match song.chords.get(i + 1) {
            Some(n) if n.bar == c.bar && n.beat > c.beat => n.beat as f32,
            _ => 4.0,
        };
        let sign = if c.bar == last && end == 4.0 { pad } else { 0.0 }; // end-repeat sign
        let room = if centred(c) {
            // Only the bars with a repeat sign need the wide margin.
            cell.width() - 2.0 * if c.bar == first || c.bar == last { pad } else { 7.0 }
        } else {
            (end - c.beat as f32) * beat_w - 4.0 - sign
        };
        const REF: f32 = 40.0; // text width is proportional to the font size
        let w = painter.layout_no_wrap(text_of(c), FontId::proportional(REF), INK).size().x;
        let f = &mut bar_font[c.bar as usize];
        *f = f.min(REF * room / w.max(1.0)).max(12.0);
    }

    for c in &song.chords {
        if c.bar < 1 || c.bar > bars {
            continue;
        }
        let cell = cell_of(c.bar);
        if cell.max.y < clip.min.y || cell.min.y > clip.max.y {
            continue; // off-screen row — skip
        }
        // Rest/shot/hold: the dots are appended and the chord is red, like BiaB.
        let col = if c.rest > 0 { ACCENT } else { INK };
        let y = cell.center().y + 4.0 * k;
        let (pos, align) = if centred(c) {
            (Pos2::new(cell.center().x, y), Align2::CENTER_CENTER)
        } else {
            (Pos2::new(cell.min.x + pad + c.beat as f32 * beat_w, y), Align2::LEFT_CENTER)
        };
        painter.text(
            pos,
            align,
            text_of(c),
            FontId::proportional(bar_font[c.bar as usize].floor()),
            col,
        );
    }

    // Auto-follow: keep the active bar in the top third of the viewport.
    if follow {
        if let Some(cell) = active_cell {
            follow_into_view(ui, cell, false);
        }
    }

    clicked_tick
}

/// Scroll the enclosing `ScrollArea` so `target` sits in the first third of the
/// viewport (top third when `horizontal` is false, left third when true).
fn follow_into_view(ui: &Ui, target: Rect, horizontal: bool) {
    // Keep the active element this far into the viewport (0.25 = first quarter).
    const POS: f32 = 0.25;
    let clip = ui.clip_rect();
    let shifted = if horizontal {
        let s = clip.width() * POS;
        Rect::from_min_max(
            Pos2::new(target.left() - s, target.top()),
            Pos2::new(target.right() - s, target.bottom()),
        )
    } else {
        let s = clip.height() * POS;
        Rect::from_min_max(
            Pos2::new(target.left(), target.top() - s),
            Pos2::new(target.right(), target.bottom() - s),
        )
    };
    ui.scroll_to_rect(shifted, Some(egui::Align::Min));
}

// ---- Staff notation -------------------------------------------------------

const DEG: [i32; 12] = [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6];
const ACC: [bool; 12] = [
    false, true, false, true, false, false, true, false, true, false, true, false,
];

/// Absolute diatonic step index (C-major lattice). E4 = 37.
fn staff_step(pitch: u8) -> i32 {
    let oct = pitch as i32 / 12;
    let pc = (pitch % 12) as usize;
    oct * 7 + DEG[pc]
}

/// The melody laid out in rows of a few bars, like a printed score: shared by
/// the staff and the tablature. Rows share the width; the page scrolls down.
struct Systems {
    painter: egui::Painter,
    origin: Pos2,
    width: f32,
    row_h: f32,
    per_row: u32,
    bars: u32,
    left: f32,
    bar_w: f32,
    clicked: Option<u32>,
}

const CHORD_BAND: f32 = 34.0; // chord names above each row
const ROW_GAP: f32 = 8.0;

impl Systems {
    /// `body_h`: height of a row without its chord names. `left`: room for the clef.
    fn new(ui: &mut Ui, song: &Song, body_h: f32, left: f32) -> Self {
        let end = song.melody.iter().map(|n| n.tick + n.dur).max().unwrap_or(0).max(1);
        let bars = end.div_ceil(TICKS_PER_BAR);
        let width = ui.available_width();
        let per_row = if width < 560.0 { 2 } else { 4 };
        let row_h = CHORD_BAND + body_h + ROW_GAP;
        let size = Vec2::new(width, bars.div_ceil(per_row) as f32 * row_h);
        let (resp, painter) = ui.allocate_painter(size, Sense::click());
        let mut sys = Self {
            painter,
            origin: resp.rect.min,
            width,
            row_h,
            per_row,
            bars,
            left,
            bar_w: (width - left - 10.0) / per_row as f32,
            clicked: None,
        };
        if resp.clicked() {
            sys.clicked = resp.interact_pointer_pos().and_then(|p| sys.tick_at(p));
        }
        sys
    }

    /// Start of the beat under a point.
    fn tick_at(&self, p: Pos2) -> Option<u32> {
        let row = ((p.y - self.origin.y) / self.row_h).max(0.0) as u32;
        let x = ((p.x - self.origin.x - self.left) / self.bar_w).clamp(0.0, self.per_row as f32 - 0.001);
        let bar = row * self.per_row + x as u32;
        let beat = (x.fract() * 4.0) as u32;
        (bar < self.bars).then_some(bar * TICKS_PER_BAR + beat * (TICKS_PER_BAR / 4))
    }

    fn row_rect(&self, row: u32) -> Rect {
        let y = self.origin.y + row as f32 * self.row_h;
        Rect::from_min_size(Pos2::new(self.origin.x, y), Vec2::new(self.width, self.row_h - ROW_GAP))
    }

    fn row_visible(&self, row: u32) -> bool {
        let (r, clip) = (self.row_rect(row), self.painter.clip_rect());
        r.max.y >= clip.min.y && r.min.y <= clip.max.y
    }

    /// Top of the notation itself, under the chord names.
    fn body_top(&self, row: u32) -> f32 {
        self.row_rect(row).min.y + CHORD_BAND
    }

    fn row_of(&self, tick: u32) -> u32 {
        tick / TICKS_PER_BAR / self.per_row
    }

    fn bar_x(&self, col: u32) -> f32 {
        self.origin.x + self.left + col as f32 * self.bar_w
    }

    /// Notes keep clear of the bar line on their left.
    fn x_of(&self, tick: u32) -> f32 {
        let col = tick / TICKS_PER_BAR % self.per_row;
        let frac = (tick % TICKS_PER_BAR) as f32 / TICKS_PER_BAR as f32;
        self.bar_x(col) + 16.0 + frac * (self.bar_w - 20.0)
    }

    /// Paper, bar being played, horizontal lines, bar lines, numbers and chords.
    fn background(&self, song: &Song, form_bar: &dyn Fn(u16) -> u16, current_tick: u32, lines: std::ops::Range<u32>, top: f32, gap: f32) {
        let now = current_tick / TICKS_PER_BAR;
        for row in 0..self.bars.div_ceil(self.per_row) {
            if !self.row_visible(row) {
                continue;
            }
            let card = self.row_rect(row);
            self.painter.rect_filled(card, 6.0, PAPER);
            let y_of = |i: u32| self.body_top(row) + top + i as f32 * gap;
            let (y0, y1) = (y_of(lines.start), y_of(lines.end - 1));
            let used = self.per_row.min(self.bars - row * self.per_row);
            if now / self.per_row == row {
                let x = self.bar_x(now % self.per_row);
                let r = Rect::from_min_max(Pos2::new(x, card.min.y), Pos2::new(x + self.bar_w, card.max.y));
                self.painter.rect_filled(r, 6.0, NOW);
            }
            let right = self.bar_x(used);
            let stroke = Stroke::new(1.0_f32, Color32::from_gray(100));
            for i in lines.clone() {
                self.painter.hline(self.origin.x + 8.0..=right, y_of(i), stroke);
            }
            for col in 0..used {
                let x = self.bar_x(col);
                let bar = row * self.per_row + col;
                self.painter.vline(self.bar_x(col + 1), y0..=y1, stroke);
                if col == 0 {
                    self.painter.vline(x, y0..=y1, stroke);
                }
                let chart_bar = form_bar(bar as u16);
                self.painter.text(
                    Pos2::new(x + 4.0, card.min.y + 3.0),
                    Align2::LEFT_TOP,
                    chart_bar.to_string(),
                    FontId::proportional(11.0),
                    Color32::from_rgb(150, 90, 150),
                );
                for (i, c) in song.chords.iter().enumerate().filter(|(_, c)| c.bar == chart_bar) {
                    // Shrink when the next chord of the bar is close.
                    let next = song.chords.get(i + 1).filter(|n| n.bar == c.bar && n.beat > c.beat);
                    let beats = next.map_or(4, |n| n.beat) - c.beat;
                    let room = beats as f32 / 4.0 * (self.bar_w - 20.0) - 4.0;
                    let w = self.painter.layout_no_wrap(c.text.clone(), FontId::proportional(22.0), INK).size().x;
                    self.painter.text(
                        Pos2::new(x + 22.0 + c.beat as f32 / 4.0 * (self.bar_w - 26.0), card.min.y + 19.0),
                        Align2::LEFT_CENTER,
                        &c.text,
                        FontId::proportional((22.0 * (room / w.max(1.0)).min(1.0)).floor().max(10.0)),
                        INK,
                    );
                }
            }
        }
    }

    /// Playback line, and the page following it.
    fn cursor(&self, ui: &Ui, current_tick: u32, follow: bool) {
        if current_tick == 0 || current_tick / TICKS_PER_BAR >= self.bars {
            return;
        }
        let row = self.row_of(current_tick);
        let card = self.row_rect(row);
        self.painter.vline(self.x_of(current_tick), card.min.y + CHORD_BAND..=card.max.y - 4.0, Stroke::new(2.0_f32, ACCENT));
        if follow {
            follow_into_view(ui, card, false);
        }
    }
}

/// Treble-clef melody staff, notes spaced by time. `form_bar` maps a played bar
/// (0-based) to its bar in the chart. Returns the tick that was tapped.
pub fn staff(ui: &mut Ui, song: &Song, form_bar: &dyn Fn(u16) -> u16, current_tick: u32, follow: bool) -> Option<u32> {
    if song.melody.is_empty() {
        ui.label("Pas de mélodie dans ce fichier.");
        return None;
    }
    let gap = if ui.available_width() < 560.0 { 11.0f32 } else { 14.0 }; // between staff lines
    let half = gap / 2.0;
    let bottom_step = staff_step(64); // E4 bottom line
    // Room above and below for the highest and lowest notes of the song.
    let steps = || song.melody.iter().map(|n| staff_step(n.pitch) - bottom_step);
    let above = (steps().max().unwrap_or(0) - 8).max(2) as f32 * half + 8.0;
    let below = (-steps().min().unwrap_or(0)).max(2) as f32 * half + 12.0;
    let sys = Systems::new(ui, song, above + 4.0 * gap + below, gap * 3.4);
    sys.background(song, form_bar, current_tick, 0..5, above, gap);

    let p = &sys.painter;
    let baseline_of = |row: u32| sys.body_top(row) + above + 4.0 * gap;
    for row in (0..sys.bars.div_ceil(sys.per_row)).filter(|&r| sys.row_visible(r)) {
        p.text(
            Pos2::new(sys.origin.x + 10.0, baseline_of(row) - 2.0 * gap),
            Align2::LEFT_CENTER,
            "𝄞",
            FontId::proportional(gap * 3.8),
            INK,
        );
    }
    for n in &song.melody {
        let row = sys.row_of(n.tick);
        if !sys.row_visible(row) {
            continue;
        }
        let (x, baseline) = (sys.x_of(n.tick), baseline_of(row));
        let step = staff_step(n.pitch) - bottom_step;
        let y = baseline - step as f32 * half;
        let playing = current_tick >= n.tick && current_tick < n.tick + n.dur;
        let col = if playing { ACCENT } else { INK };
        draw_ledger_lines(p, x, baseline, gap, n.pitch, bottom_step);
        let r = gap * 0.43;
        p.circle_filled(Pos2::new(x, y), r, col);
        let (dx, dy) = if step < 4 { (r * 0.9, -gap * 2.8) } else { (-r * 0.9, gap * 2.8) };
        p.line_segment([Pos2::new(x + dx, y), Pos2::new(x + dx, y + dy)], Stroke::new(1.6_f32, col));
        if ACC[(n.pitch % 12) as usize] {
            p.text(Pos2::new(x - r - 2.0, y), Align2::RIGHT_CENTER, "♯", FontId::proportional(gap * 1.4), col);
        }
    }
    sys.cursor(ui, current_tick, follow);
    sys.clicked
}

fn draw_ledger_lines(painter: &egui::Painter, x: f32, baseline: f32, line_gap: f32, pitch: u8, bottom_step: i32) {
    let step = staff_step(pitch);
    let stroke = Stroke::new(1.0_f32, Color32::from_gray(90));
    let w = line_gap * 0.8;
    let ledger = |s: i32| {
        let y = baseline - (s - bottom_step) as f32 * line_gap / 2.0;
        painter.hline(x - w..=x + w, y, stroke);
    };
    // Below the staff (steps below E4).
    let mut s = bottom_step - 2;
    while s >= step {
        ledger(s);
        s -= 2;
    }
    // Above the staff (steps above F5 = bottom_step + 8).
    let mut s = bottom_step + 10;
    while s <= step {
        ledger(s);
        s += 2;
    }
}

// ---- Tablature ------------------------------------------------------------

pub fn pitch_to_tab(pitch: u8) -> Option<(usize, u8)> {
    // Choose the string giving the smallest non-negative fret (prefers higher
    // strings / lower frets), capped at fret 19.
    let mut best: Option<(usize, u8)> = None;
    for (i, &open) in STRINGS.iter().enumerate() {
        if pitch >= open {
            let fret = pitch - open;
            if fret <= 19 {
                match best {
                    Some((_, bf)) if (fret as i32) >= bf as i32 => {}
                    _ => best = Some((i, fret)),
                }
            }
        }
    }
    best
}

/// Guitar tablature of the melody: six lines, fret numbers placed by time.
/// Same conventions as [`staff`].
pub fn tablature(ui: &mut Ui, song: &Song, form_bar: &dyn Fn(u16) -> u16, current_tick: u32, follow: bool) -> Option<u32> {
    if song.melody.is_empty() {
        ui.label("Pas de mélodie à tabuler.");
        return None;
    }
    let small = ui.available_width() < 560.0;
    let (gap, font) = if small { (16.0f32, 15.0) } else { (21.0, 19.0) };
    let top = gap * 0.5;
    let sys = Systems::new(ui, song, top + 5.0 * gap + 14.0, if small { 26.0 } else { 34.0 });
    sys.background(song, form_bar, current_tick, 0..6, top, gap);

    let p = &sys.painter;
    for row in (0..sys.bars.div_ceil(sys.per_row)).filter(|&r| sys.row_visible(r)) {
        for (i, l) in ["T", "A", "B"].iter().enumerate() {
            let y = sys.body_top(row) + top + (1.3 + i as f32 * 1.2) * gap;
            p.text(Pos2::new(sys.origin.x + 16.0, y), Align2::CENTER_CENTER, *l, FontId::proportional(gap * 0.95), INK);
        }
    }
    let now = current_tick / TICKS_PER_BAR;
    for n in &song.melody {
        let row = sys.row_of(n.tick);
        if !sys.row_visible(row) {
            continue;
        }
        let Some((string, fret)) = pitch_to_tab(n.pitch) else { continue };
        // High string at the top.
        let pos = Pos2::new(sys.x_of(n.tick), sys.body_top(row) + top + (5 - string) as f32 * gap);
        let playing = current_tick >= n.tick && current_tick < n.tick + n.dur;
        let g = p.layout_no_wrap(fret.to_string(), FontId::monospace(font), if playing { ACCENT } else { INK });
        let r = Align2::CENTER_CENTER.anchor_size(pos, g.size());
        // Hide the string behind the number.
        let back = if n.tick / TICKS_PER_BAR == now { NOW } else { PAPER };
        p.rect_filled(r.shrink2(Vec2::new(-1.0, 3.0)), 0.0, back);
        p.galley(r.min, g, INK);
    }
    sys.cursor(ui, current_tick, follow);
    sys.clicked
}

// ---- Chord diagrams -------------------------------------------------------

const FRAME: Color32 = Color32::from_rgb(40, 44, 52);
const SYMBOL: Color32 = Color32::from_rgb(190, 40, 150);

/// A playable voicing: fret per string (low-E→high-E; -1 muted, 0 open) plus
/// the fretting finger for each string (0 = none/open).
#[derive(Clone, Copy)]
pub struct ChordShape {
    pub frets: [i8; 6],
    pub fingers: [u8; 6],
}

const fn sh(frets: [i8; 6], fingers: [u8; 6]) -> ChordShape {
    ChordShape { frets, fingers }
}

/// A playable shape for a major/minor triad. Common chords use familiar open
/// voicings with standard fingerings; the rest fall back to movable E-shape /
/// A-shape barre chords.
pub fn chord_shape(root_pc: u8, minor: bool) -> ChordShape {
    match (root_pc % 12, minor) {
        (0, false) => sh([-1, 3, 2, 0, 1, 0], [0, 3, 2, 0, 1, 0]), // C
        (2, false) => sh([-1, -1, 0, 2, 3, 2], [0, 0, 0, 1, 3, 2]), // D
        (4, false) => sh([0, 2, 2, 1, 0, 0], [0, 2, 3, 1, 0, 0]),  // E
        (5, false) => sh([1, 3, 3, 2, 1, 1], [1, 3, 4, 2, 1, 1]),  // F
        (7, false) => sh([3, 2, 0, 0, 0, 3], [2, 1, 0, 0, 0, 3]),  // G
        (9, false) => sh([-1, 0, 2, 2, 2, 0], [0, 0, 1, 2, 3, 0]), // A
        (2, true) => sh([-1, -1, 0, 2, 3, 1], [0, 0, 0, 2, 3, 1]), // Dm
        (4, true) => sh([0, 2, 2, 0, 0, 0], [0, 2, 3, 0, 0, 0]),   // Em
        (9, true) => sh([-1, 0, 2, 2, 1, 0], [0, 0, 2, 3, 1, 0]),  // Am
        (11, true) => sh([-1, 2, 4, 4, 3, 2], [0, 1, 3, 4, 2, 1]), // Bm
        _ => barre(root_pc, minor),
    }
}

fn barre(root_pc: u8, minor: bool) -> ChordShape {
    let fe = ((root_pc + 12 - 4) % 12) as i8; // root on the low-E string
    if (1..=7).contains(&fe) {
        if minor {
            sh([fe, fe + 2, fe + 2, fe, fe, fe], [1, 3, 4, 1, 1, 1])
        } else {
            sh([fe, fe + 2, fe + 2, fe + 1, fe, fe], [1, 3, 4, 2, 1, 1])
        }
    } else {
        let fa = ((root_pc + 12 - 9) % 12) as i8; // root on the A string
        if minor {
            sh([-1, fa, fa + 2, fa + 2, fa + 1, fa], [0, 1, 3, 4, 2, 1])
        } else {
            sh([-1, fa, fa + 2, fa + 2, fa + 2, fa], [0, 1, 2, 3, 4, 1])
        }
    }
}

/// French note name (solfège) for a pitch class.
pub fn french_name(pc: u8) -> &'static str {
    const N: [&str; 12] = [
        "Do", "Do♯", "Ré", "Mi♭", "Mi", "Fa", "Fa♯", "Sol", "Sol♯", "La", "Si♭", "Si",
    ];
    N[(pc % 12) as usize]
}

fn finger_color(f: u8) -> Color32 {
    match f {
        1 => Color32::from_rgb(190, 40, 150), // magenta
        2 => Color32::from_rgb(40, 110, 200), // blue
        3 => Color32::from_rgb(45, 150, 70),  // green
        4 => Color32::from_rgb(220, 130, 30), // orange
        _ => Color32::from_rgb(120, 120, 130),
    }
}

/// Draw a polished guitar chord diagram (title, French name, fretboard with
/// numbered finger dots, X/O markers and string names). `active` tints the
/// title (used for the currently-playing chord).
pub fn chord_diagram(ui: &mut Ui, name: &str, root_pc: u8, minor: bool, active: bool) {
    let shape = chord_shape(root_pc, minor);
    // Scale the whole diagram to the available width so dragging the panel
    // divider makes it bigger (or smaller).
    let w = ui.available_width().clamp(124.0, 460.0);
    let s = w / 150.0; // scale factor relative to the base 150px design
    let h = 214.0 * s;
    let (resp, painter) = ui.allocate_painter(Vec2::new(w, h), Sense::hover());
    let o = resp.rect.min;

    // Always on paper: the ink colours below are unreadable on the dark theme.
    let paper = if active { Color32::from_rgb(250, 242, 251) } else { Color32::from_rgb(226, 224, 230) };
    painter.rect_filled(resp.rect, 6.0 * s, paper);

    // Title: chord symbol + French name.
    painter.text(
        Pos2::new(o.x + w / 2.0, o.y + 2.0 * s),
        Align2::CENTER_TOP,
        name,
        FontId::proportional(26.0 * s),
        SYMBOL,
    );
    painter.text(
        Pos2::new(o.x + w / 2.0, o.y + 34.0 * s),
        Align2::CENTER_TOP,
        format!("{} {}", french_name(root_pc), if minor { "mineur" } else { "Majeur" }),
        FontId::proportional(13.0 * s),
        FRAME,
    );

    let nstr = 6usize;
    let nfret = 4usize;
    let left = o.x + 20.0 * s;
    let right = o.x + w - 14.0 * s;
    let top = o.y + 70.0 * s;
    let bottom = top + 100.0 * s;
    let dx = (right - left) / (nstr as f32 - 1.0);
    let dy = (bottom - top) / nfret as f32;

    let fretted: Vec<i8> = shape.frets.iter().copied().filter(|&f| f > 0).collect();
    let base = if fretted.iter().any(|&f| f > nfret as i8) {
        *fretted.iter().min().unwrap()
    } else {
        0
    };

    // Rounded fretboard frame (nut) + strings + frets.
    let frame_rect = Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom));
    painter.rect_stroke(frame_rect, 7.0 * s, Stroke::new(2.5 * s, FRAME));
    let grid = Stroke::new(1.0 * s, Color32::from_gray(150));
    for i in 1..nfret {
        let y = top + i as f32 * dy;
        painter.hline(left..=right, y, grid);
    }
    for i in 0..nstr {
        let x = left + i as f32 * dx;
        painter.vline(x, top..=bottom, Stroke::new(2.0 * s, FRAME));
    }
    // Fret numbers down the left side (1..4 for open shapes, shifted for barres).
    for i in 1..=nfret {
        let fret = if base == 0 {
            i as i32
        } else {
            base as i32 + i as i32 - 1
        };
        let y = top + (i as f32 - 0.5) * dy;
        painter.text(
            Pos2::new(left - 8.0 * s, y),
            Align2::RIGHT_CENTER,
            fret.to_string(),
            FontId::proportional(10.0 * s),
            Color32::from_gray(120),
        );
    }

    // X / O markers above the frame.
    for (si, &f) in shape.frets.iter().enumerate() {
        let x = left + si as f32 * dx;
        if f < 0 {
            // Drawn by hand: the bundled font has no ✕ glyph.
            let (c, r, st) = (Pos2::new(x, top - 12.0 * s), 4.5 * s, Stroke::new(1.8 * s, FRAME));
            painter.line_segment([c - Vec2::splat(r), c + Vec2::splat(r)], st);
            painter.line_segment([c + Vec2::new(-r, r), c + Vec2::new(r, -r)], st);
        } else if f == 0 {
            painter.circle_stroke(Pos2::new(x, top - 12.0 * s), 5.0 * s, Stroke::new(1.6 * s, FRAME));
        }
    }

    // Finger dots with numbers.
    for si in 0..nstr {
        let f = shape.frets[si];
        if f <= 0 {
            continue;
        }
        let x = left + si as f32 * dx;
        let rel = f as f32 - base as f32 + if base == 0 { 0.0 } else { 1.0 };
        let y = top + (rel - 0.5) * dy;
        let finger = shape.fingers[si];
        painter.circle_filled(Pos2::new(x, y), 10.0 * s, finger_color(finger));
        if finger > 0 {
            painter.text(Pos2::new(x, y), Align2::CENTER_CENTER, finger.to_string(),
                FontId::proportional(14.0 * s), Color32::WHITE);
        }
    }

    // Open-string names at the bottom (E A D G B E).
    const OPEN: [&str; 6] = ["E", "A", "D", "G", "B", "E"];
    for (si, lbl) in OPEN.iter().enumerate() {
        let x = left + si as f32 * dx;
        painter.text(Pos2::new(x, bottom + 6.0 * s), Align2::CENTER_TOP, *lbl,
            FontId::proportional(13.0 * s), FRAME);
    }
}

/// A compact legend mapping dot colours to finger numbers (1–4).
pub fn finger_legend(ui: &mut Ui) {
    let w = ui.available_width().min(168.0).max(120.0);
    let (resp, painter) = ui.allocate_painter(Vec2::new(w, 24.0), Sense::hover());
    let o = resp.rect.min;
    let cy = o.y + 12.0;
    painter.text(
        Pos2::new(o.x + 2.0, cy),
        Align2::LEFT_CENTER,
        "Doigts",
        FontId::proportional(11.0),
        ui.visuals().text_color(),
    );
    let mut x = o.x + 48.0;
    for f in 1..=4u8 {
        painter.circle_filled(Pos2::new(x, cy), 8.0, finger_color(f));
        painter.text(
            Pos2::new(x, cy),
            Align2::CENTER_CENTER,
            f.to_string(),
            FontId::proportional(11.0),
            Color32::WHITE,
        );
        x += 27.0;
    }
}

#[allow(dead_code)]
fn _unused(_: &Note) {}
