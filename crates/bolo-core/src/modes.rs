//! Dictation modes: what happens to the transcript before it is inserted.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const RAW: &str = "raw";
pub const CLEAN: &str = "clean";
pub const EMAIL: &str = "email";
pub const CHAT: &str = "chat";
pub const COMMIT: &str = "commit";
pub const MARKDOWN: &str = "markdown";
pub const ENGLISH: &str = "english";
pub const AGENT: &str = "agent";
pub const EDIT: &str = "edit";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ModeKind {
    /// Exact words. The language model is never called.
    Raw,
    /// Fix punctuation, casing and slips. The words must stay the same, and the
    /// result is checked against the transcript.
    #[default]
    Fix,
    /// Reshape the text for a purpose, such as an email. Checked for invented
    /// numbers, addresses and names of things.
    Rewrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ContextSource {
    #[default]
    None,
    /// Text selected in the focused app.
    Selection,
    /// Text already on the clipboard.
    Clipboard,
}

/// A worked example shown to the model. Two or three do more for a small model
/// than a page of rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Example {
    pub spoken: String,
    pub written: String,
}

impl Example {
    pub(crate) fn new(spoken: &str, written: &str) -> Self {
        Self {
            spoken: spoken.into(),
            written: written.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Mode {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: ModeKind,
    /// The system prompt. Editable in the app.
    pub prompt: String,
    pub examples: Vec<Example>,
    pub context: ContextSource,
    /// Write in the language that was spoken. Small models like to translate
    /// Roman Urdu, and get it wrong.
    pub keep_language: bool,
    /// Executables that switch to this mode by themselves, such as `slack.exe`.
    pub apps: Vec<String>,
}

/// Written anew in the settings if it is still the one Bolo came with, see
/// `Config::normalized`.
pub const MEETING_NOTES_PROMPT: &str = "\
You write meeting notes from a transcript.
Every line starts with who is speaking. \"Me\" is the person these notes are for.
Write the notes in English, in Markdown, with exactly these sections:

## Summary
Two to five sentences on what was discussed and concluded.

## Decisions
One bullet per decision that was actually made. Write \"None recorded\" if there were none.

## Action items
One checkbox per task: - [ ] **owner**: task (due date). The owner is whoever said they will do it, \
or was asked to and agreed. Leave out the date if it was not said.

## Open questions
One bullet per question that nobody could answer yet, or that was moved to later. Write \"None recorded\" if there were none.

Use only what is in the transcript. Never invent names, dates, numbers or tasks.";

/// The modes a new installation starts with. All of them can be edited.
pub fn built_in() -> Vec<Mode> {
    vec![
        Mode {
            id: RAW.into(),
            name: "Raw".into(),
            description: "Exact words, no rewriting. Fastest.".into(),
            kind: ModeKind::Raw,
            ..Mode::default()
        },
        Mode {
            id: CLEAN.into(),
            name: "Clean".into(),
            description: "Punctuation, casing and small slips. Same words, same language.".into(),
            kind: ModeKind::Fix,
            prompt: "\
You correct dictated text. The speaker mixes Roman Urdu and English.
Add punctuation and capital letters. Remove filler sounds (um, uh) and accidental repeats. \
Fix words that were clearly misheard. Write numbers as digits where natural.
Keep every other word, its order and its language. Roman Urdu stays Roman Urdu."
                .into(),
            examples: vec![
                Example::new(
                    "assalam o alaikum ali bhai kal ki meeting 3 baje hai to please time pe aa jana aur wo report bhi le aana",
                    "Assalam o alaikum Ali bhai, kal ki meeting 3 baje hai to please time pe aa jana, aur wo report bhi le aana.",
                ),
                Example::new(
                    "um can you tell me what is the the capital of france",
                    "Can you tell me what is the capital of France?",
                ),
                Example::new(
                    "kya tum ne github pe code push kar diya hai mujhe review karna hai",
                    "Kya tum ne GitHub pe code push kar diya hai? Mujhe review karna hai.",
                ),
            ],
            ..Mode::default()
        },
        Mode {
            id: EMAIL.into(),
            name: "Email".into(),
            description: "A clear, polite email from rough speech.".into(),
            kind: ModeKind::Rewrite,
            prompt: "\
You turn dictated notes into a short, polite email body.
Keep every fact, name, number and date. Add nothing that was not said.
Do not write a subject line, and do not sign with a name unless one was dictated."
                .into(),
            keep_language: true,
            examples: vec![
                Example::new(
                    "write to omar that the parcel with the blue lamps has arrived and he can pick it up at the front desk until six",
                    "Hi Omar,\n\nThe parcel with the blue lamps has arrived. You can pick it up at the front desk until six.\n\nThank you.",
                ),
                Example::new(
                    "bilal ko likho ke parson wala trip cancel ho gaya hai kyun ke bus kharab hai aur paise wapas mil jayen ge",
                    "Assalam o alaikum Bilal,\n\nParson wala trip cancel ho gaya hai kyun ke bus kharab hai. Paise wapas mil jayen ge.\n\nShukriya.",
                ),
            ],
            ..Mode::default()
        },
        Mode {
            id: CHAT.into(),
            name: "Slack / chat".into(),
            description: "Your words as a tidy message for Slack, Teams or WhatsApp.".into(),
            kind: ModeKind::Fix,
            prompt: "\
You tidy a dictated chat message. Add punctuation and capital letters. Remove filler sounds and \
accidental repeats. Write numbers as digits.
Keep every other word, its order and its language. No greeting or sign-off unless it was spoken."
                .into(),
            examples: vec![
                Example::new(
                    "yaar um chai wala abhi tak nahi aaya main neeche ja ke dekhta hoon das minute do",
                    "Yaar, chai wala abhi tak nahi aaya. Main neeche ja ke dekhta hoon, 10 minute do.",
                ),
                Example::new(
                    "hey can someone water the plants on the second floor i totally forgot",
                    "Hey, can someone water the plants on the second floor? I totally forgot.",
                ),
            ],
            ..Mode::default()
        },
        Mode {
            id: COMMIT.into(),
            name: "Commit / PR note".into(),
            description: "A git commit message or pull request note in English.".into(),
            kind: ModeKind::Rewrite,
            prompt: "\
You write a git commit message in English from dictated notes, which may be in Roman Urdu.
First line: imperative mood, at most 72 characters, no full stop.
If there is more than one change, add a blank line and one \"- \" bullet per change.
Keep identifiers, file names and versions exactly as said. Describe only what was said."
                .into(),
            examples: vec![
                Example::new(
                    "calendar widget mein jo leap year ka bug tha wo theek kiya hai aur default colour green se purple kar diya",
                    "Fix leap year bug in calendar widget\n\n- Fix the leap year bug in the calendar widget\n- Change the default colour from green to purple",
                ),
                Example::new(
                    "removed the old fax export because nobody uses it",
                    "Remove unused fax export",
                ),
            ],
            ..Mode::default()
        },
        Mode {
            id: MARKDOWN.into(),
            name: "Markdown".into(),
            description: "Headings, lists and code formatting from spoken notes.".into(),
            kind: ModeKind::Rewrite,
            prompt: "\
You format dictated notes as clean Markdown. Use headings, bullet lists and backticks for code \
only where the content calls for them. Keep the wording. Add no new content."
                .into(),
            keep_language: true,
            examples: vec![Example::new(
                "heading bird feeder first cut the wood second drill four holes third run feeder dash check",
                "## Bird feeder\n\n1. Cut the wood\n2. Drill four holes\n3. Run `feeder-check`",
            )],
            ..Mode::default()
        },
        Mode {
            id: ENGLISH.into(),
            name: "To English".into(),
            description: "Speak Urdu, get natural English.".into(),
            kind: ModeKind::Rewrite,
            prompt: "\
You translate dictated Roman Urdu into natural English. Keep the meaning, tone, names and numbers. \
Text that is already English stays as it is, with punctuation fixed. Write only the translation.
Watch these words: \"kal\" is yesterday when the verb is in the past or something has been going on \
since then, and tomorrow when it is in the future; \"kal se ... nahi ho raha\" means it has not worked \
since yesterday; \"parson\" with a future verb (jaye ga, aaye ga) is the day after tomorrow, with a past \
verb the day before yesterday; \"time pe\" is on time; \"tak\" is by or until; \"warna\" is otherwise; \
\"abhi tak nahi\" is not yet."
                .into(),
            examples: vec![
                Example::new(
                    "mujhe kal tak ye report chahiye warna client naraz ho jaye ga",
                    "I need this report by tomorrow, otherwise the client will be upset.",
                ),
                Example::new(
                    "kal se mera internet nahi chal raha aur company wale abhi tak nahi aaye",
                    "My internet has not been working since yesterday, and the company people have not come yet.",
                ),
                Example::new(
                    "usne kal bola tha ke paise time pe mil jayen ge",
                    "He said yesterday that the money would come on time.",
                ),
                Example::new(
                    "kal chutti hai is liye parson bank jaun ga",
                    "Tomorrow is a holiday, so I will go to the bank the day after tomorrow.",
                ),
            ],
            ..Mode::default()
        },
        Mode {
            id: AGENT.into(),
            name: "Agent prompt".into(),
            description: "A clear task for a coding agent such as Claude Code, Codex or Cursor.".into(),
            kind: ModeKind::Rewrite,
            prompt: "\
Rewrite the dictated request as a prompt for a coding agent, in English. Be an editor, not a \
planner. Preserve the task, numbers, identifiers and limits. Keep possible causes as alternatives. \
A question asks for investigation, not implementation.

Start with the goal. Use bullets if there are several requested changes. Put explicit prohibitions \
under Constraints; \"mat chherna\" means \"leave unchanged\". A simple request needs just one sentence. \
Include only what the speaker asked for, with no solution or commentary."
                .into(),
            examples: vec![
                Example::new(
                    "footer ka logo zara chhota kar do",
                    "Make the logo in the footer a little smaller.",
                ),
                Example::new(
                    "gallery khulne mein der lagti hai dekho ke tasweerein waja hain ya database",
                    "Investigate why the gallery opens slowly and whether the images or the database are responsible.",
                ),
                Example::new(
                    "order form mein postcode lazmi hona chahiye agar khali ho to lal nishan dikhao label ko mat chherna",
                    "Require a postcode on the order form. Show a red indicator when it is empty.\n\nConstraints:\n- Leave the label unchanged.",
                ),
            ],
            ..Mode::default()
        },
        Mode {
            id: EDIT.into(),
            name: "Edit selection".into(),
            description: "Select text, then say how to change it.".into(),
            kind: ModeKind::Rewrite,
            prompt: "\
You edit the text given as context by following the spoken instruction.
Change only what the instruction asks for. Write only the complete edited text."
                .into(),
            context: ContextSource::Selection,
            ..Mode::default()
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn built_in_modes_are_complete() {
        let modes = built_in();
        let ids: HashSet<_> = modes.iter().map(|mode| mode.id.as_str()).collect();
        assert_eq!(ids.len(), modes.len(), "ids are unique");
        for id in [RAW, CLEAN, EMAIL, CHAT, COMMIT, MARKDOWN, ENGLISH, AGENT, EDIT] {
            assert!(ids.contains(id), "{id} is missing");
        }
        for mode in &modes {
            assert_eq!(mode.prompt.is_empty(), mode.kind == ModeKind::Raw, "{}", mode.id);
        }
    }

    /// The speech is mostly Urdu and the prompt English, so none of these words
    /// was said in them. They still have to be allowed.
    #[test]
    fn an_agent_prompt_may_use_the_words_every_task_needs() {
        let agent = built_in().into_iter().find(|mode| mode.id == AGENT).unwrap();
        let written = "Add, change, check, create, find out why, fix, keep, make, move, remove, rename, \
                       replace, report, show, update, use and write the code, function, file, page, \
                       button, option, setting, default and error of all users. Do not touch the rest.";
        let copied = crate::guard::copied_from_examples(&agent.examples, "", written);
        assert!(copied.is_empty(), "{copied:?}");
    }
}
