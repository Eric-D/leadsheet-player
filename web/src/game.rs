//! « Jeu »: notes sliding towards a line, to play along on a real guitar. Same
//! orientation as the tablature (high string on top), one colour per string.

use crate::notation::{chord_shape, pitch_to_tab};
use egui::{vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui};
use leadsheet::{Song, TICKS_PER_BAR};

const STAGE: Color32 = Color32::from_rgb(20, 22, 30); // dark in both themes
const DARK: Color32 = Color32::from_rgb(18, 20, 26);
const BEAT: u32 = TICKS_PER_BAR / 4;
/// Low E to high E.
const COLORS: [Color32; 6] = [
    Color32::from_rgb(255, 105, 97),
    Color32::from_rgb(255, 209, 77),
    Color32::from_rgb(90, 176, 255),
    Color32::from_rgb(255, 158, 64),
    Color32::from_rgb(96, 211, 130),
    Color32::from_rgb(205, 140, 255),
];
const NAMES: [&str; 6] = ["E", "A", "D", "G", "B", "E"];

/// A chord of the performance: start, end, index in `song.chords`.
type Played = (u32, u32, usize);

/// Chords from the one sounding at `from` up to `to`, following the repeats.
fn chords_between(song: &Song, form_bar: &dyn Fn(u16) -> u16, from: u32, to: u32, total: u32) -> Vec<Played> {
    let in_bar = |bar: u32| {
        let chart = form_bar(bar as u16);
        let here = song.chords.iter().enumerate().filter(move |(_, c)| c.bar == chart);
        here.map(move |(i, c)| (bar * TICKS_PER_BAR + c.beat as u32 * BEAT, i))
    };
    let mut first = from / TICKS_PER_BAR;
    while first > 0 && !in_bar(first).any(|(t, _)| t <= from) {
        first -= 1;
    }
    let last = to.min(total.saturating_sub(1)) / TICKS_PER_BAR;
    let starts: Vec<(u32, usize)> = (first..=last).flat_map(in_bar).collect();
    let end = |i: usize| starts.get(i + 1).map_or((last + 1) * TICKS_PER_BAR, |n| n.0);
    (0..starts.len()).map(|i| (starts[i].0, end(i), starts[i].1)).filter(|c| c.1 > from).collect()
}

/// `chords`: show the chords to strum instead of the melody. `total`: length of
/// the performance in ticks; `form_bar` maps its bars (0-based) to the chart.
pub fn highway(ui: &mut Ui, song: &Song, form_bar: &dyn Fn(u16) -> u16, minor: &dyn Fn(usize) -> bool, now: u32, total: u32, chords: bool) {
    let (resp, p) = ui.allocate_painter(ui.available_size(), Sense::hover());
    let area = resp.rect;
    p.rect_filled(area, 12.0, STAGE);

    let small = area.width() < 560.0;
    let strip = (area.height() * 0.17).clamp(44.0, 84.0); // chord names
    let lanes = Rect::from_min_max(area.min + vec2(0.0, strip), area.max - vec2(0.0, 24.0));
    // Not too far apart on a tall screen: the eye must take in all six.
    let gap = (lanes.height() / 6.0).min(if small { 58.0 } else { 96.0 });
    let top = lanes.center().y - gap * 3.0;
    let y_of = |string: usize| top + (5 - string) as f32 * gap + gap / 2.0;
    let (y0, y1) = (top, top + 6.0 * gap);

    let hit = area.min.x + if small { 84.0 } else { (area.width() * 0.17).max(110.0) };
    let bars = if small { 1.25 } else { 2.0 };
    let px = (area.max.x - hit) / (bars * TICKS_PER_BAR as f32);
    let x_of = |tick: u32| hit + (tick as f32 - now as f32) * px;
    let ahead = now + (bars * TICKS_PER_BAR as f32) as u32;
    let behind = now.saturating_sub(((hit - area.min.x) / px) as u32);

    // Beats, bars and their number in the chart.
    for t in (behind / BEAT..=ahead.min(total) / BEAT).map(|b| b * BEAT) {
        let bar = t % TICKS_PER_BAR == 0;
        let col = Color32::from_white_alpha(if bar { 70 } else { 20 });
        p.vline(x_of(t), y0..=y1, Stroke::new(if bar { 2.0_f32 } else { 1.0 }, col));
        if bar && t < total {
            let n = form_bar((t / TICKS_PER_BAR) as u16).to_string();
            p.text(Pos2::new(x_of(t) + 5.0, y1 + 3.0), Align2::LEFT_TOP, n, FontId::proportional(13.0), Color32::from_gray(150));
        }
    }
    for s in 0..6 {
        let w = 3.4 - 0.4 * s as f32; // thicker low strings
        p.hline(area.x_range(), y_of(s), Stroke::new(w, COLORS[s].gamma_multiply(0.45)));
    }

    // The line to play on, brighter on each beat.
    let pulse = 1.0 - (now % BEAT) as f32 / BEAT as f32;
    let glow = Rect::from_min_max(Pos2::new(hit - 7.0, y0), Pos2::new(hit + 7.0, y1));
    p.rect_filled(glow, 7.0, Color32::from_white_alpha((25.0 + 70.0 * pulse) as u8));
    p.vline(hit, y0..=y1, Stroke::new(3.0_f32, Color32::WHITE));

    let r = gap * 0.36;
    let fret = |x: f32, string: usize, text: &str, fill: Color32, lit: bool, r: f32| {
        let c = Pos2::new(x, y_of(string));
        if lit {
            p.circle_filled(c, r * 1.35, COLORS[string].gamma_multiply(0.35));
        }
        p.circle_filled(c, r, fill);
        if lit {
            p.circle_stroke(c, r, Stroke::new(3.0_f32, Color32::WHITE));
        }
        p.text(c, Align2::CENTER_CENTER, text, FontId::proportional(r * 1.45), DARK);
    };

    let played = chords_between(song, form_bar, behind, ahead, total);
    if chords {
        // Nearest drawn last, on top.
        for &(start, end, i) in played.iter().rev() {
            let c = &song.chords[i];
            let on = (start..end).contains(&now);
            // One stroke per beat…
            for t in (start..end).step_by(BEAT as usize).filter(|&t| t > now) {
                let bar = Rect::from_center_size(Pos2::new(x_of(t), (y0 + y1) / 2.0), vec2(8.0, y1 - y0 - gap * 0.5));
                p.rect_filled(bar, 4.0, Color32::from_white_alpha(50));
            }
            if end <= now || c.root > 11 {
                continue;
            }
            // …and the fingers, which stay on the line as long as the chord lasts.
            let x = if on { hit } else { x_of(start) };
            for (s, &f) in chord_shape(c.root, minor(i)).frets.iter().enumerate() {
                if f < 0 {
                    p.text(Pos2::new(x, y_of(s)), Align2::CENTER_CENTER, "×", FontId::proportional(r * 1.8), Color32::from_gray(150));
                } else {
                    fret(x, s, &f.to_string(), COLORS[s], on && now % BEAT < BEAT / 3, r);
                }
            }
        }
    } else {
        // (note start, end, string, fret), earliest first.
        let notes: Vec<(u32, u32, usize, u8)> = (song.melody.iter())
            .filter(|n| n.tick < ahead && n.tick + n.dur.max(1) > behind)
            .filter_map(|n| pitch_to_tab(n.pitch).map(|(s, f)| (n.tick, n.tick + n.dur.max(1), s, f)))
            .collect();
        let sounding = |start: u32, end: u32| (start..end).contains(&now);
        let fill = |end: u32, s: usize| if end <= now { COLORS[s].gamma_multiply(0.25) } else { COLORS[s] };
        // The number waits on the line while the note lasts.
        let x_head = |start: u32, end: u32| if sounding(start, end) { hit } else { x_of(start) };
        // Durations first, so that they never cross a number.
        for &(start, end, s, _) in &notes {
            let (x, tail, y) = (x_head(start, end), x_of(end) - 4.0, y_of(s));
            if tail > x + r {
                let t = Rect::from_min_max(Pos2::new(x, y - r * 0.45), Pos2::new(tail, y + r * 0.45));
                p.rect_filled(t, r * 0.45, fill(end, s).gamma_multiply(0.6));
            }
        }
        for (i, &(start, end, s, f)) in notes.iter().enumerate().rev() {
            // Smaller when the next one on the string follows closely.
            let next = notes[i + 1..].iter().find(|n| n.2 == s && n.0 > start);
            let prev = notes[..i].iter().rev().find(|n| n.2 == s && n.0 < start);
            let space = next.map_or(u32::MAX, |n| n.0 - start).min(prev.map_or(u32::MAX, |n| start - n.0));
            let size = (space as f32 * px / 2.0 - 1.0).clamp(r * 0.5, r);
            fret(x_head(start, end), s, &f.to_string(), fill(end, s), sounding(start, end), size);
        }
    }

    // String names, over whatever passes behind.
    let label = Rect::from_min_max(Pos2::new(area.min.x, y0), Pos2::new(area.min.x + 30.0, y1));
    p.rect_filled(label, 0.0, STAGE);
    for s in 0..6 {
        p.text(Pos2::new(area.min.x + 15.0, y_of(s)), Align2::CENTER_CENTER, NAMES[s], FontId::proportional(18.0), COLORS[s]);
    }

    // Chord names, the current one waiting above the line.
    let y = area.min.y + strip / 2.0;
    let size = strip * 0.62;
    let mut limit = f32::INFINITY; // left edge of the next name
    for &(start, _, i) in played.iter().rev().filter(|c| c.1 > now) {
        let on = start <= now;
        let col = if on { Color32::WHITE } else { Color32::from_gray(150) };
        let g = p.layout_no_wrap(song.chords[i].text.clone(), FontId::proportional(if on { size } else { size * 0.75 }), col);
        let mut x = (if on { hit } else { x_of(start) }) - g.size().x / 2.0;
        if on {
            x = x.min(limit - g.size().x - 10.0); // pushed out by the next one
        }
        limit = x;
        p.galley(Pos2::new(x, y - g.size().y / 2.0), g, col);
    }
}
