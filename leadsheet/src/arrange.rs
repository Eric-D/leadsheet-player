//! Combine a [`Song`] (what to play) with a [`Style`] (how to play it) into a
//! flat list of playable note events. This is the seam the audio engine can
//! consume instead of computing accompaniment itself.

use crate::model::{Song, TICKS_PER_BAR};
use crate::style::Style;

/// Chord-tone intervals (from the root) for a Band-in-a-Box chord-type index
/// (see `type_suffix` in `formats::biab`). Three notes at most: 7ths and
/// extensions are left out, but no voicing may contain a note that CONTRADICTS
/// the chord (a major 3rd under a sus4, a perfect 5th under a b5…).
fn voicing(ext: u8) -> &'static [u8] {
    match ext {
        32 | 33 => &[0, 3, 6],          // dim7, dim
        17 => &[0, 3, 8],               // m#5
        16 | 18..=23 => &[0, 3, 7],     // minor family (m, m6, m7, …)
        3 | 88 => &[0, 4, 6],           // (b5), 7b5
        4 | 56 => &[0, 4, 8],           // +, 7#5
        15 => &[0, 2, 7],               // sus2
        128 | 134 | 177 | 184 => &[0, 5, 7], // 7sus, 9sus, sus4
        40 => &[0, 7],                  // power chord
        _ => &[0, 4, 7],                // major / dominant / default
    }
}

/// Active substyle (1 = A, 2 = B) at `bar`, from the decoded part markers.
fn part_at(song: &Song, bar: u16) -> u8 {
    let mut cur = 1u8;
    for &(b, p) in &song.part_markers {
        if b <= bar {
            cur = p;
        } else {
            break;
        }
    }
    cur
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Melody,
    Bass,
    Comp,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub tick: u32,
    pub pitch: u8,
    pub vel: u8,
    pub dur: u32,
    pub instrument: u8,
    pub part: Part,
}

/// Produce events: the melody as-is, plus bass + comped chords on the style's
/// pattern beats. (Skeleton: comps triads; no 7ths yet.)
pub fn arrange(song: &Song, style: &Style) -> Vec<Event> {
    let beat = TICKS_PER_BAR / 4;
    let mut out = Vec::new();

    for n in &song.melody {
        out.push(Event {
            tick: n.tick,
            pitch: n.pitch,
            vel: n.vel,
            dur: n.dur,
            instrument: 0,
            part: Part::Melody,
        });
    }

    for (i, c) in song.chords.iter().enumerate() {
        if c.root > 11 {
            continue; // slash-bass marker, not a chord
        }
        let start = c.tick;
        // A chord lasts until the next one (or one bar for the last). Staying
        // within this span means syncopated bars (several chords) never overlap.
        let end = song
            .chords
            .get(i + 1)
            .map(|n| n.tick)
            .unwrap_or(start + TICKS_PER_BAR)
            .max(start + beat);
        let ivs = voicing(c.ext); // quality-aware: minor 3rd for minor chords, etc.
        // The bass plays the slash note when there is one (D/F# → F#).
        let bass_pc = if c.bass <= 11 { c.bass } else { c.root };

        let mut emit = |t: u32, onset: bool| {
            let bar_no = (t / TICKS_PER_BAR) as u16 + 1;
            let beat_in_bar = ((t / beat) % 4) as u8;
            // Substyle B comps on every beat (busier); A uses the style pattern.
            let comp_on = part_at(song, bar_no) == 2 || style.comp.beats.contains(&beat_in_bar);
            let bass_on = style.bass.beats.contains(&beat_in_bar);
            // Always voice the chord at its onset, so every chord change sounds
            // (crucial for syncopation); fill the rest on the pattern beats.
            if onset || bass_on {
                out.push(Event { tick: t, pitch: 36 + bass_pc, vel: 90, dur: beat, instrument: style.bass.instrument, part: Part::Bass });
            }
            if onset || comp_on {
                for &iv in ivs {
                    out.push(Event { tick: t, pitch: 48 + c.root + iv, vel: 55, dur: beat, instrument: style.comp.instrument, part: Part::Comp });
                }
            }
        };

        emit(start, true);
        let mut t = (start / beat + 1) * beat; // next beat slot
        while t < end {
            emit(t, false);
            t += beat;
        }
    }

    out.sort_by_key(|e| e.tick);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Chord, Song};

    /// Pitch classes played by `part` on the first beat of a one-chord song.
    fn played(root: u8, ext: u8, bass: u8, part: Part) -> Vec<u8> {
        let mut s = Song::default();
        s.chords = vec![Chord { bar: 1, beat: 0, tick: 0, text: String::new(), root, ext, bass, rest: 0 }];
        arrange(&s, &Style::default())
            .into_iter()
            .filter(|e| e.part == part && e.tick == 0)
            .map(|e| e.pitch % 12)
            .collect()
    }

    #[test]
    fn slash_chord_plays_its_bass_note() {
        assert_eq!(played(2, 1, 6, Part::Bass), [6], "D/F# → F#");
        assert_eq!(played(2, 1, 0, Part::Bass), [0], "D/C → C (pitch class 0 is a real bass)");
        assert_eq!(played(2, 1, 255, Part::Bass), [2], "D → D");
        assert_eq!(played(2, 1, 6, Part::Comp), [2, 6, 9], "the chord itself is unchanged");
    }

    #[test]
    fn voicings_match_the_chord_quality() {
        for (ext, want) in [
            (1, vec![0, 4, 7]),   // C
            (64, vec![0, 4, 7]),  // C7
            (19, vec![0, 3, 7]),  // Cm7
            (17, vec![0, 3, 8]),  // Cm#5
            (33, vec![0, 3, 6]),  // Cdim
            (3, vec![0, 4, 6]),   // C(b5)
            (88, vec![0, 4, 6]),  // C7b5
            (4, vec![0, 4, 8]),   // C+
            (56, vec![0, 4, 8]),  // C7#5
            (15, vec![0, 2, 7]),  // Csus2
            (128, vec![0, 5, 7]), // C7sus
            (134, vec![0, 5, 7]), // C9sus
            (177, vec![0, 5, 7]), // Csus4
            (184, vec![0, 5, 7]), // Csus4
            (40, vec![0, 7]),     // C5
        ] {
            assert_eq!(played(0, ext, 255, Part::Comp), want, "chord type {ext}");
        }
    }

    #[test]
    fn minor_chord_voices_minor_third_not_major() {
        let mut s = Song::default();
        s.chords = vec![Chord { bar: 1, beat: 0, tick: 0, text: "Em".into(), root: 4, ext: 16, bass: 255, rest: 0 }];
        let comp: Vec<u8> = arrange(&s, &Style::default())
            .into_iter()
            .filter(|e| e.part == Part::Comp)
            .map(|e| e.pitch)
            .collect();
        assert!(comp.contains(&55), "Em must comp G (minor 3rd, 48+4+3)");
        assert!(!comp.contains(&56), "Em must NOT comp G# (major 3rd, 48+4+4)");
    }
}
