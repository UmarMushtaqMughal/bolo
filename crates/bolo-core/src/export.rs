//! Transcript files: plain text, Markdown, SubRip subtitles and JSON.

use serde::{Deserialize, Serialize};

use crate::history::{Entry, EntryKind, TimedText};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Txt,
    Md,
    Srt,
    Json,
}

impl Format {
    pub const ALL: [Self; 4] = [Self::Txt, Self::Md, Self::Srt, Self::Json];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Md => "md",
            Self::Srt => "srt",
            Self::Json => "json",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| {
            format
                .extension()
                .eq_ignore_ascii_case(name.trim_start_matches('.'))
        })
    }
}

pub fn render(entry: &Entry, segments: &[TimedText], format: Format) -> String {
    match format {
        Format::Txt => text(entry, segments),
        Format::Md => markdown(entry, segments),
        Format::Srt => subtitles(segments),
        Format::Json => json(entry, segments),
    }
}

fn text(entry: &Entry, segments: &[TimedText]) -> String {
    let speakers = segments.iter().any(|segment| !segment.speaker.is_empty());
    if entry.kind == EntryKind::Dictation || !speakers {
        return format!("{}\n", entry.final_text.trim());
    }
    paragraphs(segments)
        .into_iter()
        .map(|part| format!("{}: {}\n", part.speaker, part.text))
        .collect::<Vec<_>>()
        .join("\n")
}

fn markdown(entry: &Entry, segments: &[TimedText]) -> String {
    let title = if entry.title.is_empty() {
        "Transcript"
    } else {
        &entry.title
    };
    let mut output = format!("# {title}\n\n");
    if entry.duration_ms > 0 {
        output.push_str(&format!("Length: {}\n\n", clock(entry.duration_ms)));
    }
    if !entry.notes.trim().is_empty() {
        output.push_str(entry.notes.trim());
        output.push_str("\n\n## Transcript\n\n");
    }
    if segments.is_empty() {
        output.push_str(entry.final_text.trim());
        output.push('\n');
        return output;
    }
    for part in paragraphs(segments) {
        let speaker = if part.speaker.is_empty() {
            String::new()
        } else {
            format!("**{}:** ", part.speaker)
        };
        output.push_str(&format!("`{}` {speaker}{}\n\n", clock(part.start_ms), part.text));
    }
    output.truncate(output.trim_end().len());
    output.push('\n');
    output
}

/// Merge neighbouring segments of one speaker into readable paragraphs.
fn paragraphs(segments: &[TimedText]) -> Vec<TimedText> {
    const MAX_CHARACTERS: usize = 600;
    const NEW_PARAGRAPH_AFTER_MS: i64 = 2_500;
    let mut merged: Vec<TimedText> = Vec::new();
    for segment in segments {
        match merged.last_mut() {
            Some(last)
                if last.speaker == segment.speaker
                    && last.text.len() + segment.text.len() < MAX_CHARACTERS
                    && segment.start_ms - last.end_ms < NEW_PARAGRAPH_AFTER_MS =>
            {
                last.text.push(' ');
                last.text.push_str(segment.text.trim());
                last.end_ms = segment.end_ms;
            }
            _ => merged.push(TimedText {
                text: segment.text.trim().to_owned(),
                ..segment.clone()
            }),
        }
    }
    merged
}

/// SubRip. Long segments are split so a cue never exceeds two lines.
fn subtitles(segments: &[TimedText]) -> String {
    const LINE: usize = 42;
    let mut output = String::new();
    let mut number = 0;
    for segment in segments {
        let mut text = segment.text.trim().to_owned();
        if !segment.speaker.is_empty() {
            text = format!("{}: {text}", segment.speaker);
        }
        let lines = wrap(&text, LINE);
        let total: usize = lines
            .iter()
            .map(|line| line.chars().count())
            .sum::<usize>()
            .max(1);
        let length = (segment.end_ms - segment.start_ms).max(1);
        let mut done = 0usize;
        for cue in lines.chunks(2) {
            let start = segment.start_ms + length * done as i64 / total as i64;
            done += cue.iter().map(|line| line.chars().count()).sum::<usize>();
            let end = segment.start_ms + length * done as i64 / total as i64;
            number += 1;
            output.push_str(&format!(
                "{number}\n{} --> {}\n{}\n\n",
                srt_time(start),
                srt_time(end),
                cue.join("\n")
            ));
        }
    }
    output
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

#[derive(Serialize)]
struct Document<'a> {
    title: &'a str,
    kind: EntryKind,
    created: String,
    duration_ms: i64,
    model: &'a str,
    text: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    notes: &'a str,
    segments: &'a [TimedText],
}

fn json(entry: &Entry, segments: &[TimedText]) -> String {
    let document = Document {
        title: &entry.title,
        kind: entry.kind,
        created: iso_time(entry.created_ms),
        duration_ms: entry.duration_ms,
        model: &entry.model,
        text: &entry.final_text,
        notes: &entry.notes,
        segments,
    };
    serde_json::to_string_pretty(&document).unwrap_or_default() + "\n"
}

fn srt_time(ms: i64) -> String {
    let ms = ms.max(0);
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

fn clock(ms: i64) -> String {
    let seconds = ms.max(0) / 1_000;
    if seconds >= 3_600 {
        format!("{}:{:02}:{:02}", seconds / 3_600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

/// UTC time as `2026-12-27T16:19:23Z`.
pub fn iso_time(unix_ms: i64) -> String {
    let seconds = unix_ms.div_euclid(1_000);
    let (year, month, day) = civil_date(seconds.div_euclid(86_400));
    let time = seconds.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3_600,
        time / 60 % 60,
        time % 60
    )
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_date(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(start_ms: i64, end_ms: i64, speaker: &str, text: &str) -> TimedText {
        TimedText {
            start_ms,
            end_ms,
            speaker: speaker.into(),
            text: text.into(),
        }
    }

    fn meeting() -> (Entry, Vec<TimedText>) {
        let entry = Entry {
            title: "Sprint call".into(),
            created_ms: 1_798_388_363_000,
            duration_ms: 65_000,
            final_text: "Salam sab ko. Deadline Friday hai.".into(),
            notes: "## Summary\nShip on Friday.".into(),
            ..Entry::new(EntryKind::Meeting)
        };
        let segments = vec![
            segment(0, 1_500, "Me", "Salam sab ko."),
            segment(1_800, 3_000, "Me", "Shuru karein?"),
            segment(3_200, 5_000, "Speaker 1", "Deadline Friday hai."),
        ];
        (entry, segments)
    }

    #[test]
    fn subtitles_have_valid_times_and_numbers() {
        let (entry, segments) = meeting();
        let srt = render(&entry, &segments, Format::Srt);
        assert!(srt.starts_with("1\n00:00:00,000 --> 00:00:01,500\nMe: Salam sab ko.\n\n2\n"));
        assert!(srt.contains("3\n00:00:03,200 --> 00:00:05,000\nSpeaker 1: Deadline Friday hai."));
    }

    #[test]
    fn long_segments_become_several_short_cues() {
        let words = vec!["lafz"; 60].join(" ");
        let srt = subtitles(&[segment(0, 30_000, "", &words)]);
        let cues: Vec<&str> = srt.trim().split("\n\n").collect();
        assert!(cues.len() >= 3);
        for cue in &cues {
            let lines: Vec<&str> = cue.lines().skip(2).collect();
            assert!(
                lines.len() <= 2 && lines.iter().all(|line| line.len() <= 42),
                "{cue}"
            );
        }
        assert!(cues.last().unwrap().contains("--> 00:00:30,000"), "ends on time");
    }

    #[test]
    fn markdown_merges_a_speaker_and_keeps_notes() {
        let (entry, segments) = meeting();
        let markdown = render(&entry, &segments, Format::Md);
        assert!(markdown.starts_with("# Sprint call\n\nLength: 01:05\n\n## Summary"));
        assert!(markdown.contains("`00:00` **Me:** Salam sab ko. Shuru karein?"));
        assert!(markdown.contains("`00:03` **Speaker 1:** Deadline Friday hai."));
    }

    #[test]
    fn text_and_json() {
        let (entry, segments) = meeting();
        let text = render(&entry, &segments, Format::Txt);
        assert_eq!(
            text,
            "Me: Salam sab ko. Shuru karein?\n\nSpeaker 1: Deadline Friday hai.\n"
        );
        let json: serde_json::Value = serde_json::from_str(&render(&entry, &segments, Format::Json)).unwrap();
        assert_eq!(json["segments"][2]["speaker"], "Speaker 1");
        assert_eq!(json["created"], "2026-12-27T16:19:23Z");
    }

    #[test]
    fn dates_are_correct_across_leap_years() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_time(951_782_400_000), "2000-02-29T00:00:00Z");
        assert_eq!(iso_time(1_709_251_199_000), "2024-02-29T23:59:59Z");
        assert_eq!(iso_time(1_735_689_600_000), "2025-01-01T00:00:00Z");
    }

    #[test]
    fn formats_parse_from_extensions() {
        assert_eq!(Format::parse(".SRT"), Some(Format::Srt));
        assert_eq!(Format::parse("docx"), None);
    }
}
