//! Meeting notes from a transcript, small enough steps for a small model.
//!
//! A long meeting does not fit in a light model's context, so each part is
//! first reduced to facts and the notes are written from those.

use std::time::Duration;

use crate::history::TimedText;
use crate::llm::{Lane, LlmClient, LlmError};
use crate::prompt::Message;
use crate::{calendar, guard, numbers};

/// Characters of transcript per step, about 3,000 tokens of Roman Urdu.
const PART: usize = 6_500;
const STEP_TIMEOUT: Duration = Duration::from_secs(240);

const FACTS_PROMPT: &str = "\
You extract facts from one part of a meeting transcript. The transcript may mix Roman Urdu and English.
Write short English bullets: what was discussed, what was decided, and every task with who does it \
and by when, if that was said.
Use only what is in the transcript. Never guess names, dates or numbers. Write only the bullets.";

/// Write notes for a meeting. `progress` receives values from 0.0 to 1.0.
pub fn write(
    segments: &[TimedText],
    notes_prompt: &str,
    model: &LlmClient,
    mut progress: impl FnMut(f32),
) -> Result<String, LlmError> {
    let parts = split(segments);
    let steps = if parts.len() > 1 { parts.len() + 1 } else { 1 };
    let material = if parts.len() > 1 {
        let mut facts = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            progress(index as f32 / steps as f32);
            facts.push(ask(model, FACTS_PROMPT, "transcript", part, 500)?);
        }
        facts.join("\n")
    } else {
        parts.first().cloned().unwrap_or_default()
    };
    progress((steps - 1) as f32 / steps as f32);
    let label = if parts.len() > 1 { "facts" } else { "transcript" };
    let mut notes = ask(model, notes_prompt, label, &material, 900)?;

    let transcript: String = parts.join("\n");
    let doubtful = guard::doubtful(&transcript, &notes);
    if !doubtful.is_empty() {
        notes.push_str(&format!(
            "\n\n> Please check: {} {} not found in the transcript.",
            doubtful.join(", "),
            if doubtful.len() == 1 { "was" } else { "were" }
        ));
    }
    progress(1.0);
    Ok(notes)
}

fn ask(
    model: &LlmClient,
    system: &str,
    label: &str,
    material: &str,
    max_tokens: u32,
) -> Result<String, LlmError> {
    let messages = [
        Message::new("system", system),
        Message::new("user", format!("<{label}>\n{material}\n</{label}>")),
    ];
    let reply = model.complete(&messages, max_tokens, Lane::Background, STEP_TIMEOUT)?;
    Ok(guard::strip_wrapping(&reply.text))
}

/// Lines of "Speaker: text", grouped into parts that fit the model.
fn split(segments: &[TimedText]) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut speaker = "";
    for segment in segments {
        // Small models get Urdu numbers and days wrong.
        let text = calendar::to_english(&numbers::to_digits(segment.text.trim()));
        if text.is_empty() {
            continue;
        }
        let is_full = parts.last().is_none_or(|part| part.len() + text.len() > PART);
        if is_full {
            parts.push(String::new());
        }
        let Some(part) = parts.last_mut() else { continue };
        // Every part says who is speaking, also when it begins mid-sentence.
        if !segment.speaker.is_empty() && (is_full || segment.speaker != speaker) {
            if !is_full {
                part.push('\n');
            }
            part.push_str(&format!("{}: ", segment.speaker));
        }
        part.push_str(&text);
        part.push(' ');
        speaker = &segment.speaker;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(speaker: &str, text: &str) -> TimedText {
        TimedText {
            speaker: speaker.into(),
            text: text.into(),
            ..TimedText::default()
        }
    }

    #[test]
    fn short_meetings_stay_in_one_part() {
        let parts = split(&[
            segment("Me", "salam"),
            segment("Me", "shuru karein"),
            segment("Them", "ji"),
        ]);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].trim(), "Me: salam shuru karein \nThem: ji");
    }

    #[test]
    fn numbers_and_days_are_worked_out_before() {
        let parts = split(&[segment("Them", "agli meeting saumwar ko das baje hogi")]);
        assert_eq!(parts[0].trim(), "Them: agli meeting Monday ko 10 baje hogi");
        assert!(guard::doubtful(&parts[0], "- Next meeting on Monday at 10").is_empty());
        assert_eq!(
            guard::doubtful(&parts[0], "- Next meeting on Tuesday at 11"),
            ["11", "Tuesday"]
        );
    }

    #[test]
    fn long_meetings_are_split_without_losing_text() {
        let line = "kaam ho gaya hai ".repeat(20);
        let segments: Vec<_> = (0..60).map(|_| segment("Me", &line)).collect();
        let parts = split(&segments);
        assert!(parts.len() > 1 && parts.iter().all(|part| part.len() <= PART + 8));
        assert!(
            parts.iter().all(|part| part.starts_with("Me: ")),
            "every part names the speaker"
        );
        let words: usize = parts.iter().map(|part| part.matches("kaam").count()).sum();
        assert_eq!(words, 60 * 20);
    }
}
