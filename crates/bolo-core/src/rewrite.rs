//! From what was heard to what gets inserted.
//!
//! Whatever goes wrong here, the transcript itself always comes out: a dead,
//! slow or misbehaving language model never costs the user their words.

use std::time::Duration;

use serde::Serialize;

use crate::config::LlmConfig;
use crate::guard;
use crate::llm::{Lane, LlmClient, LlmError};
use crate::modes::{ContextSource, Mode, ModeKind};
use crate::prompt;
use crate::vocabulary::Vocabulary;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub text: String,
    /// The language model's version is in use.
    pub rewritten: bool,
    /// Why the transcript was used unchanged, for the overlay and the history.
    pub notice: Option<String>,
    pub rewrite_ms: i64,
}

/// Turn a transcript into the final text for `mode`. `model` is the language
/// model to use, or the reason there is none right now.
pub fn finish(
    heard: &str,
    context: Option<&str>,
    mode: &Mode,
    vocabulary: &Vocabulary,
    settings: &LlmConfig,
    model: Result<&LlmClient, LlmError>,
) -> Outcome {
    let transcript = vocabulary.apply(heard.trim());
    let as_heard = |notice: Option<String>, rewrite_ms: i64| Outcome {
        text: transcript.clone(),
        rewritten: false,
        notice,
        rewrite_ms,
    };
    if transcript.is_empty() || mode.kind == ModeKind::Raw {
        return as_heard(None, 0);
    }
    // "Haan" or "ok thanks" has nothing to fix; do not make the user wait.
    if mode.kind == ModeKind::Fix && transcript.split_whitespace().count() <= 2 {
        return Outcome {
            text: capitalized(&transcript),
            ..as_heard(None, 0)
        };
    }
    if mode.context == ContextSource::Selection && context.is_none_or(|text| text.trim().is_empty()) {
        return as_heard(
            Some("No text was selected, so what you said was inserted as it is.".into()),
            0,
        );
    }
    let model = match model {
        Ok(model) => model,
        Err(reason) => return as_heard(Some(not_rewritten(&reason.to_string())), 0),
    };

    let limit = prompt::max_tokens(mode.kind, &transcript, context);
    let timeout = Duration::from_millis(u64::from(settings.timeout_ms));
    let ask = |mode: &Mode, lane, timeout| {
        let messages = prompt::rewrite(mode, vocabulary, settings.strict, &transcript, context);
        model.complete(&messages, limit, lane, timeout)
    };
    let mut reply = ask(mode, Lane::Dictation, timeout);
    if let Ok(first) = &reply {
        let source = format!("{transcript} {}", context.unwrap_or_default());
        let left = timeout.saturating_sub(first.elapsed);
        if settings.strict && !guard::copied_from_examples(&mode.examples, &source, &first.text).is_empty() {
            // Without the examples there is nothing to copy. The other lane keeps
            // the usual prompt cached for the next dictation.
            let without_examples = Mode {
                examples: Vec::new(),
                ..mode.clone()
            };
            let waited = first.elapsed;
            reply = ask(&without_examples, Lane::Background, left).map(|mut second| {
                second.elapsed += waited;
                second
            });
        }
    }
    let reply = match reply {
        Ok(reply) => reply,
        Err(error) => {
            let waited = match error {
                LlmError::TimedOut(_) => i64::from(settings.timeout_ms),
                _ => 0,
            };
            return as_heard(Some(not_rewritten(&error.to_string())), waited);
        }
    };
    let rewrite_ms = reply.elapsed.as_millis() as i64;
    if reply.truncated {
        return as_heard(Some(not_rewritten("the reply was cut short")), rewrite_ms);
    }
    match guard::review(
        mode.kind,
        &transcript,
        context.unwrap_or_default(),
        &reply.text,
        settings.strict,
    ) {
        Ok(text) => Outcome {
            // The model may undo a preferred spelling; put it back.
            text: vocabulary.apply(&text),
            rewritten: true,
            notice: None,
            rewrite_ms,
        },
        Err(reason) => as_heard(Some(not_rewritten(&reason.to_string())), rewrite_ms),
    }
}

fn not_rewritten(reason: &str) -> String {
    format!("Exact words used: {}.", reason.trim_end_matches('.'))
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::Endpoint;
    use crate::modes;
    use crate::net::Reach;
    use crate::testing::serve;

    const SPOKEN: &str = "kya tum ne kal wali file bhej di thi ya nahi";

    fn mode(id: &str) -> Mode {
        modes::built_in().into_iter().find(|mode| mode.id == id).unwrap()
    }

    /// A language model that always says the same thing.
    fn model_saying(reply: &str) -> LlmClient {
        let body = serde_json::json!({
            "choices": [{ "message": { "content": reply }, "finish_reason": "stop" }]
        });
        let url = serve("200 OK", body.to_string(), Duration::ZERO);
        LlmClient::new(Endpoint::LlamaCpp { url, api_key: None }, Reach::Loopback)
    }

    fn run(id: &str, spoken: &str, reply: &str) -> Outcome {
        let model = model_saying(reply);
        finish(
            spoken,
            None,
            &mode(id),
            &Vocabulary::default(),
            &LlmConfig::default(),
            Ok(&model),
        )
    }

    #[test]
    fn a_good_rewrite_is_used() {
        let outcome = run(
            modes::CLEAN,
            SPOKEN,
            "Kya tum ne kal wali file bhej di thi ya nahi?",
        );
        assert_eq!(outcome.text, "Kya tum ne kal wali file bhej di thi ya nahi?");
        assert!(outcome.rewritten && outcome.notice.is_none());
    }

    #[test]
    fn an_answer_is_not_used() {
        let outcome = run(
            modes::CLEAN,
            SPOKEN,
            "Haan, main ne file kal raat ko email kar di thi aap ko.",
        );
        assert_eq!(outcome.text, SPOKEN);
        assert!(outcome.notice.unwrap().starts_with("Exact words used"));
    }

    #[test]
    fn an_unreachable_model_falls_back_to_the_transcript() {
        let outcome = finish(
            SPOKEN,
            None,
            &mode(modes::EMAIL),
            &Vocabulary::default(),
            &LlmConfig::default(),
            Err(LlmError::Unreachable("http://127.0.0.1:11434".into())),
        );
        assert_eq!(outcome.text, SPOKEN);
        assert!(!outcome.rewritten);
        assert!(outcome.notice.unwrap().contains("no language model is running"));
    }

    #[test]
    fn raw_mode_never_calls_the_model_but_applies_your_rules() {
        let mut vocabulary = Vocabulary::default();
        vocabulary.replacements.push(crate::vocabulary::Replacement {
            from: "cargo dot toml".into(),
            to: "Cargo.toml".into(),
            match_case: false,
        });
        let outcome = finish(
            "open cargo dot toml",
            None,
            &mode(modes::RAW),
            &vocabulary,
            &LlmConfig::default(),
            Err(LlmError::Loading),
        );
        assert_eq!(outcome.text, "open Cargo.toml");
        assert!(outcome.notice.is_none(), "not a fallback");
    }

    #[test]
    fn very_short_speech_skips_the_model() {
        let outcome = finish(
            "haan theek",
            None,
            &mode(modes::CLEAN),
            &Vocabulary::default(),
            &LlmConfig::default(),
            Err(LlmError::Loading),
        );
        assert_eq!(outcome.text, "Haan theek");
        assert!(outcome.notice.is_none());
    }

    #[test]
    fn editing_without_a_selection_explains_itself() {
        let outcome = run(modes::EDIT, "make it shorter", "irrelevant");
        assert_eq!(outcome.text, "make it shorter");
        assert!(outcome.notice.unwrap().contains("No text was selected"));
    }
}
