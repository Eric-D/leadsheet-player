//! Minimal Standard MIDI File reader → the common model. Decodes tempo, an
//! optional title, and the note events (with durations) of ONE voice — the
//! melody — into `Song.melody`. Chords are left empty (a future pass could infer
//! them from the other tracks).

use crate::model::{Note, ParseError, Song, PPQ, TICKS_PER_BAR};

/// Channel 10 (0-based 9) is percussion in General MIDI: never a melody.
const DRUM_CHANNEL: u8 = 9;

/// Notes starting beyond this are a corrupt delta time, not music (~2 h 45 at
/// 120 BPM). Keeps every tick far from `u32` overflow downstream.
const MAX_TICK: u64 = 5_000 * TICKS_PER_BAR as u64;

const TRUNCATED: ParseError = ParseError::Format("truncated MIDI file");

/// Bounds-checked reader over one chunk: a malformed file yields an error, it
/// never panics (a panic in the wasm build kills the whole app).
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn done(&self) -> bool {
        self.pos >= self.data.len()
    }
    fn peek(&self) -> Result<u8, ParseError> {
        self.data.get(self.pos).copied().ok_or(TRUNCATED)
    }
    fn u8(&mut self) -> Result<u8, ParseError> {
        let b = self.peek()?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], ParseError> {
        let end = self.pos.checked_add(n).ok_or(TRUNCATED)?;
        let s = self.data.get(self.pos..end).ok_or(TRUNCATED)?;
        self.pos = end;
        Ok(s)
    }
    /// Variable-length quantity (at most 4 bytes, per the spec).
    fn vlq(&mut self) -> Result<u32, ParseError> {
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self.u8()?;
            v = (v << 7) | (c & 0x7f) as u32;
            if c & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(ParseError::Format("invalid MIDI length"))
    }
}

/// The notes of one channel of one track: a candidate for the melody.
struct Voice {
    channel: u8,
    track_name: String,
    notes: Vec<Note>,
}

impl Voice {
    fn named_melody(&self) -> bool {
        let n = self.track_name.to_lowercase();
        ["melod", "mélod", "lead", "vocal", "voice", "voix", "chant"]
            .iter()
            .any(|k| n.contains(k))
    }

    /// Mostly one note at a time, as a sung or picked line is.
    fn single_line(&self) -> bool {
        let mut onsets: Vec<u32> = self.notes.iter().map(|n| n.tick).collect();
        onsets.sort_unstable();
        onsets.dedup();
        onsets.len() * 10 >= self.notes.len() * 9
    }

    fn mean_pitch(&self) -> u32 {
        self.notes.iter().map(|n| n.pitch as u32).sum::<u32>() / self.notes.len().max(1) as u32
    }
}

/// Pick the melody: a track that says so, else the highest single-note line.
/// Percussion is never a candidate.
fn pick_melody(voices: Vec<Voice>) -> Vec<Note> {
    voices
        .into_iter()
        .filter(|v| v.channel != DRUM_CHANNEL && !v.notes.is_empty())
        .max_by_key(|v| (v.named_melody(), v.single_line(), v.mean_pitch()))
        .map(|v| v.notes)
        .unwrap_or_default()
}

/// A MIDI text event: UTF-8 when valid, else Latin-1.
fn text(raw: &[u8]) -> String {
    let s = match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => raw.iter().map(|&b| b as char).collect(),
    };
    s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string()
}

pub fn parse(data: &[u8]) -> Result<Song, ParseError> {
    if data.len() < 14 || &data[0..4] != b"MThd" {
        return Err(ParseError::Format("not a MIDI file"));
    }
    // Header: length(4) format(2) track count(2) division(2).
    let header_len = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let division = u16::from_be_bytes([data[12], data[13]]);
    if division & 0x8000 != 0 {
        return Err(ParseError::Format("SMPTE-timed MIDI files are not supported"));
    }
    let division = division.max(1) as u64; // ticks per quarter

    let mut file = Cursor::new(data);
    file.take(8)?;
    file.take(header_len)?;

    let mut title = String::new();
    let mut tempo: Option<(u64, u16)> = None; // earliest tempo event (tick, bpm)
    let mut voices: Vec<Voice> = Vec::new();
    let mut track_no = 0usize;

    // Read chunks until the data runs out rather than trusting the declared
    // track count; unknown chunk types are skipped, as the spec asks.
    while data.len() - file.pos >= 8 {
        let id = file.take(4)?;
        let len = file.take(4)?;
        let len = u32::from_be_bytes([len[0], len[1], len[2], len[3]]) as usize;
        let chunk = match file.take(len) {
            Ok(chunk) => chunk,
            Err(_) if track_no > 0 => break, // stray bytes after the last track
            Err(e) => return Err(e),
        };
        if id != b"MTrk" {
            continue;
        }

        let mut c = Cursor::new(chunk);
        let mut tick = 0u64;
        let mut status = 0u8;
        let mut name = String::new();
        // Sounding notes: (channel, pitch, velocity, start tick).
        let mut active: Vec<(u8, u8, u8, u32)> = Vec::new();
        let first_voice = voices.len();

        while !c.done() {
            tick += c.vlq()? as u64;
            if c.peek()? & 0x80 != 0 {
                status = c.u8()?;
            }
            let t = tick * PPQ as u64 / division;
            if t > MAX_TICK {
                return Err(ParseError::Format("MIDI file with absurd timing"));
            }
            let t = t as u32;
            match status {
                0xFF => {
                    let kind = c.u8()?;
                    let len = c.vlq()? as usize;
                    let body = c.take(len)?;
                    match (kind, body) {
                        (0x51, &[a, b, d]) => {
                            let us = u32::from_be_bytes([0, a, b, d]);
                            if us > 0 && tempo.map_or(true, |(at, _)| tick < at) {
                                let bpm = (60_000_000.0 / us as f64).round().clamp(1.0, 999.0);
                                tempo = Some((tick, bpm as u16));
                            }
                        }
                        (0x03, _) if name.is_empty() => name = text(body),
                        (0x2F, _) => break,
                        _ => {}
                    }
                    status = 0; // meta and SysEx events cancel running status
                }
                0xF0 | 0xF7 => {
                    let len = c.vlq()? as usize;
                    c.take(len)?;
                    status = 0;
                }
                0x80..=0x9F => {
                    let ch = status & 0x0F;
                    let pitch = c.u8()? & 0x7F;
                    let vel = c.u8()? & 0x7F;
                    if status >= 0x90 && vel > 0 {
                        active.push((ch, pitch, vel, t));
                    } else if let Some(i) = active.iter().position(|a| (a.0, a.1) == (ch, pitch)) {
                        let (_, _, vel, start) = active.remove(i);
                        let note = Note { tick: start, pitch, vel, dur: (t - start).max(1) };
                        match voices[first_voice..].iter_mut().find(|v| v.channel == ch) {
                            Some(v) => v.notes.push(note),
                            None => voices.push(Voice { channel: ch, track_name: String::new(), notes: vec![note] }),
                        }
                    }
                }
                0xA0..=0xBF | 0xE0..=0xEF => {
                    c.take(2)?;
                }
                0xC0..=0xDF => {
                    c.take(1)?;
                }
                _ => return Err(ParseError::Format("invalid MIDI event")),
            }
        }

        // The first track's name is the song title by convention.
        if track_no == 0 {
            title = name.clone();
        }
        for v in &mut voices[first_voice..] {
            v.track_name = name.clone();
        }
        track_no += 1;
    }
    if track_no == 0 {
        return Err(ParseError::Format("MIDI file without any track"));
    }

    let mut melody = pick_melody(voices);
    melody.sort_by_key(|n| n.tick);
    let bars = melody
        .iter()
        .map(|n| ((n.tick + n.dur) / TICKS_PER_BAR) as u16 + 1)
        .max()
        .unwrap_or(0);
    Ok(Song {
        title,
        tempo_bpm: tempo.map_or(120, |(_, bpm)| bpm),
        melody,
        bars,
        form_bars: bars,
        chorus_begin: 1,
        chorus_end: bars.max(1),
        choruses: 1,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(format: u8, tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut v = b"MThd\0\0\0\x06".to_vec();
        v.extend([0, format, 0, tracks.len() as u8, 0, 240]); // 240 PPQ
        for t in tracks {
            v.extend(b"MTrk");
            v.extend((t.len() as u32).to_be_bytes());
            v.extend(t);
        }
        v
    }
    fn name(s: &str) -> Vec<u8> {
        let mut v = vec![0, 0xFF, 0x03, s.len() as u8];
        v.extend(s.as_bytes());
        v
    }
    /// Quarter notes one after the other on `ch`, then end-of-track.
    fn line(ch: u8, pitches: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        for &p in pitches {
            v.extend([0, 0x90 | ch, p, 100, 0x81, 0x70, 0x80 | ch, p, 0]); // 240 ticks
        }
        v.extend([0, 0xFF, 0x2F, 0]);
        v
    }
    const TEMPO_90: [u8; 7] = [0, 0xFF, 0x51, 3, 0x0A, 0x2C, 0x2B];

    fn pitches(s: &Song) -> Vec<u8> {
        s.melody.iter().map(|n| n.pitch).collect()
    }

    #[test]
    fn format1_title_tempo_and_named_melody() {
        let mut head = name("Ma chanson");
        head.extend(TEMPO_90);
        head.extend([0, 0xFF, 0x2F, 0]);
        let with = |n: &str, l: Vec<u8>| [name(n), l].concat();
        let s = parse(&file(
            1,
            &[
                head,
                with("Basse", line(1, &[36, 38])),
                with("Batterie", line(9, &[99, 98, 97])),
                with("Mélodie", line(3, &[60, 62, 64])),
                with("Cordes", line(6, &[80, 81])), // higher, but not the melody
            ],
        ))
        .unwrap();
        assert_eq!(s.title, "Ma chanson");
        assert_eq!(s.tempo_bpm, 90);
        assert_eq!(pitches(&s), [60, 62, 64]);
        // 240 PPQ in the file → 120 PPQ in the model; velocity is kept.
        assert_eq!((s.melody[1].tick, s.melody[1].dur, s.melody[1].vel), (120, 120, 100));
        assert_eq!((s.chorus_begin, s.chorus_end, s.choruses), (1, 1, 1));
    }

    #[test]
    fn format0_picks_highest_line_and_never_drums() {
        // One track, interleaved channels: bass (0), lead (1), drums (9).
        let mut t = vec![];
        for (b, m) in [(36, 72), (38, 74)] {
            t.extend([0, 0x90, b, 90, 0, 0x91, m, 90, 0, 0x99, 100, 90]);
            t.extend([0x81, 0x70, 0x80, b, 0, 0, 0x81, m, 0, 0, 0x89, 100, 0]);
        }
        assert_eq!(pitches(&parse(&file(0, &[t])).unwrap()), [72, 74]);
    }

    #[test]
    fn running_status_and_note_on_zero() {
        // Only the first event carries a status byte; velocity 0 = note off.
        let t = vec![0, 0x90, 60, 100, 120, 60, 0, 0, 64, 100, 120, 64, 0];
        assert_eq!(pitches(&parse(&file(0, &[t])).unwrap()), [60, 64]);
    }

    #[test]
    fn unknown_chunks_are_skipped() {
        let mut f = file(1, &[]);
        f.extend(b"XFIH\0\0\0\x02ab");
        f.extend(&file(1, &[line(0, &[60])])[14..]);
        assert_eq!(pitches(&parse(&f).unwrap()), [60]);
    }

    #[test]
    fn malformed_files_never_panic() {
        let mut head = name("Titre");
        head.extend(TEMPO_90);
        let good = file(1, &[head, line(0, &[60, 62]), line(9, &[40])]);
        for cut in 0..good.len() {
            let _ = parse(&good[..cut]);
        }
        for i in 0..good.len() {
            for b in [0x00, 0x7F, 0x80, 0x90, 0xF0, 0xFF] {
                let mut bad = good.clone();
                bad[i] = b;
                let _ = parse(&bad);
            }
        }
        assert!(parse(&file(1, &[vec![0, 0x90, 60]])).is_err());
        // Stray bytes after the last track don't lose the song.
        let trailing = [&good[..], &[0xAB; 20]].concat();
        assert_eq!(pitches(&parse(&trailing).unwrap()), [60, 62]);
        assert!(parse(&file(1, &[])).is_err());
    }

    /// BiaB's own MIDI export of a private sample: same melody as its `.MGU`.
    #[test]
    fn biab_export_matches_mgu() {
        let read = |n: &str| std::fs::read(format!("../private/samples/{n}")).ok();
        let (Some(mid), Some(mgu)) = (read("stand_by_me.MID"), read("stand_by_me.MGU")) else {
            eprintln!("SKIPPED: private sample stand_by_me absent");
            return;
        };
        let (a, b) = (parse(&mid).unwrap(), crate::formats::biab::parse(&mgu).unwrap());
        assert_eq!((a.title.as_str(), a.tempo_bpm), ("stand by me", 80));
        assert_eq!(pitches(&a), pitches(&b));
    }
}
