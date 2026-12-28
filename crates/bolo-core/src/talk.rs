//! Who speaks when in a transcript, small enough for a list of many meetings.

use serde::Serialize;

use crate::history::TimedText;
use crate::notes::ME;

/// Pieces of time in a strip.
const PIECES: usize = 120;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Overview {
    /// The user first, then the others in the order in which they begin.
    pub voices: Vec<String>,
    /// Who speaks most in each piece of time: the number of a voice, counted from
    /// 1, or 0 for nobody.
    pub strip: Vec<u8>,
}

pub fn overview(segments: &[TimedText], duration_ms: i64) -> Overview {
    let mut voices: Vec<String> = Vec::new();
    for segment in segments {
        if !voices.contains(&segment.speaker) {
            voices.push(segment.speaker.clone());
        }
    }
    // The order among the others stays.
    voices.sort_by_key(|voice| voice != ME);

    let end = segments.iter().map(|segment| segment.end_ms).max().unwrap_or(0);
    let length = duration_ms.max(end).max(1);
    let mut spoken = vec![vec![0i64; voices.len()]; PIECES];
    let begin = |piece: usize| length * piece as i64 / PIECES as i64;
    for segment in segments {
        let voice = voices
            .iter()
            .position(|voice| *voice == segment.speaker)
            .unwrap_or(0);
        let first = (segment.start_ms.max(0) * PIECES as i64 / length) as usize;
        for (piece, voices) in spoken.iter_mut().enumerate().skip(first) {
            let overlap = segment.end_ms.min(begin(piece + 1)) - segment.start_ms.max(begin(piece));
            if overlap <= 0 {
                break;
            }
            voices[voice] += overlap;
        }
    }
    let strip = spoken
        .iter()
        .enumerate()
        .map(|(piece, voices)| {
            let (voice, most) = voices
                .iter()
                .enumerate()
                .max_by_key(|(_, spoken)| **spoken)
                .unwrap_or((0, &0));
            // A word in a long piece of time is not worth a mark.
            let is_heard = *most * 6 > begin(piece + 1) - begin(piece);
            if is_heard {
                u8::try_from(voice + 1).unwrap_or(u8::MAX)
            } else {
                0
            }
        })
        .collect();
    Overview { voices, strip }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(speaker: &str, start_ms: i64, end_ms: i64) -> TimedText {
        TimedText {
            start_ms,
            end_ms,
            speaker: speaker.into(),
            text: "haan".into(),
        }
    }

    #[test]
    fn a_strip_shows_who_speaks_most() {
        let segments = [
            said("Speaker 2", 0, 30_000),
            said("Speaker 1", 30_000, 50_000),
            said(ME, 60_000, 90_000),
            said("Speaker 2", 70_000, 74_000),
        ];
        let overview = overview(&segments, 120_000);
        assert_eq!(overview.voices, [ME, "Speaker 2", "Speaker 1"]);
        assert_eq!(overview.strip.len(), PIECES);
        assert_eq!(overview.strip[10], 2);
        assert_eq!(overview.strip[40], 3);
        assert_eq!(overview.strip[55], 0, "nobody speaks");
        assert_eq!(overview.strip[85], 1);
        assert_eq!(overview.strip[119], 0);
    }

    #[test]
    fn odd_transcripts_do_no_harm() {
        assert!(overview(&[], 0).voices.is_empty());
        // Longer than the recording says, and out of order.
        let segments = [said(ME, 50_000, 90_000), said("Them", -20, 4_000)];
        let overview = overview(&segments, 10);
        assert_eq!(overview.strip[0], 2);
        assert_eq!(overview.strip[119], 1);
    }
}
