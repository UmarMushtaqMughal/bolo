//! Checks a rewrite against what was actually said.
//!
//! Small local models sometimes answer the dictation instead of editing it,
//! translate it, or add facts. A prompt alone does not stop that, so every
//! reply is compared with the transcript. When it fails, the transcript is used.
//!
//! Roman Urdu has no fixed spelling (`nahi`, `nahin`, `nhi`), so words are
//! compared by their consonants as well as letter by letter.

use std::fmt;
use std::ops::Range;

use crate::modes::{Example, ModeKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejection {
    Empty,
    TooLong,
    /// Words that were never said.
    AddedWords(Vec<String>),
    /// Words that went missing.
    DroppedWords(Vec<String>),
    InventedNumber(String),
    InventedAddress(String),
    ScriptChanged,
}

impl fmt::Display for Rejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sample = |words: &[String]| words.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        match self {
            Self::Empty => write!(formatter, "the rewrite was empty"),
            Self::TooLong => write!(formatter, "the rewrite was much longer than the speech"),
            Self::AddedWords(words) => {
                write!(formatter, "the rewrite added words: {}", sample(words))
            }
            Self::DroppedWords(words) => {
                write!(formatter, "the rewrite dropped words: {}", sample(words))
            }
            Self::InventedNumber(number) => {
                write!(
                    formatter,
                    "the rewrite contains a number that was not said: {number}"
                )
            }
            Self::InventedAddress(address) => {
                write!(
                    formatter,
                    "the rewrite contains an address that was not said: {address}"
                )
            }
            Self::ScriptChanged => write!(formatter, "the rewrite switched to another script"),
        }
    }
}

/// Clean up `written` and, when `strict`, verify it against `spoken`.
/// `context` is text the user supplied (a selection or the clipboard).
pub fn review(
    kind: ModeKind,
    spoken: &str,
    context: &str,
    written: &str,
    strict: bool,
) -> Result<String, Rejection> {
    let written = strip_wrapping(written);
    if written.is_empty() {
        return Err(Rejection::Empty);
    }
    if !strict {
        return Ok(written);
    }

    let source = format!("{spoken} {context}");
    let spoken_words = words(spoken);
    let written_words = words(&written);

    // Formatting an email legitimately adds some words; an essay does not.
    let limit = match kind {
        ModeKind::Rewrite => words(&source).len() * 5 / 2 + 40,
        _ => spoken_words.len() * 3 / 2 + 8,
    };
    if written_words.len() > limit {
        return Err(Rejection::TooLong);
    }
    if let Some(address) = invented_address(&source, &written) {
        return Err(Rejection::InventedAddress(address));
    }
    if let Some(number) = invented_number(&source, &written) {
        return Err(Rejection::InventedNumber(number));
    }

    if kind == ModeKind::Fix {
        if has_non_latin(&written) && !has_non_latin(spoken) {
            return Err(Rejection::ScriptChanged);
        }
        let added = unsupported(&written_words, &spoken_words);
        if added.len() > 1 + written_words.len() / 6 {
            return Err(Rejection::AddedWords(added));
        }
        let kept: Vec<String> = spoken_words
            .iter()
            .filter(|word| !is_filler(word))
            .cloned()
            .collect();
        let dropped = unsupported(&kept, &written_words);
        if dropped.len() > 1 + kept.len() / 6 {
            return Err(Rejection::DroppedWords(dropped));
        }
        return Ok(restore_particles(&spoken_words, written));
    }
    Ok(written)
}

/// Words nobody notices, which may well be the same in an example and an answer.
const COMMON: &[&str] = &[
    "the", "and", "for", "from", "with", "was", "were", "has", "have", "had", "not", "its", "that", "this",
    "she", "they", "you", "her", "his", "our", "their", "your", "will", "can", "should", "would", "could",
    "please", "before", "after", "until", "about", "hai", "hain", "mein", "main", "aur", "kar", "gaya",
    "gayi", "gaye", "raha", "rahi", "rahe", "tha", "thi", "par", "tak", "bhi", "kya", "nahi", "abhi", "hoon",
    "hun",
];

/// Content words the model took from an example instead of from the speech.
/// Small models do that when an example resembles what was said.
pub fn copied_from_examples(examples: &[Example], source: &str, written: &str) -> Vec<String> {
    let said = words(source);
    let is_content = |word: &String| word.len() > 2 && !is_number(word) && !COMMON.contains(&word.as_str());
    // Words an example passes on unchanged. Others are translations or phrasing,
    // which an answer may share.
    let passed_on: Vec<String> = examples
        .iter()
        .flat_map(|example| {
            let result = words(&example.written);
            words(&example.spoken)
                .into_iter()
                .filter(move |word| result.contains(word))
        })
        .filter(is_content)
        .collect();
    let copied: Vec<String> = words(written)
        .into_iter()
        .filter(|word| passed_on.contains(word))
        .collect();
    unsupported(&copied, &said)
}

/// Urdu's smallest words. Speech recognition hears them well, but a small
/// language model likes to exchange one for another, which changes the meaning.
const PARTICLES: [&str; 6] = ["ka", "ki", "ke", "ko", "ne", "se"];

/// Put back exchanged particles: "Pakistan ko azadi kab mili" must not become
/// "Pakistan ki azadi kab mili".
fn restore_particles(spoken: &[String], written: String) -> String {
    let tokens: Vec<(Range<usize>, String)> = word_ranges(&written)
        .into_iter()
        .filter_map(|range| {
            let word = words(&written[range.clone()]).pop()?;
            Some((range, word))
        })
        .collect();

    // cost[i][j]: edits between the words of `spoken` from i and of `written` from j.
    let (rows, columns) = (spoken.len(), tokens.len());
    let mut cost = vec![vec![0usize; columns + 1]; rows + 1];
    for i in (0..=rows).rev() {
        for j in (0..=columns).rev() {
            cost[i][j] = if i == rows {
                columns - j
            } else if j == columns {
                rows - i
            } else {
                let step = usize::from(spoken[i] != tokens[j].1);
                (cost[i + 1][j + 1] + step)
                    .min(cost[i + 1][j] + 1)
                    .min(cost[i][j + 1] + 1)
            };
        }
    }

    let mut result = written.clone();
    let mut shift = 0isize;
    let (mut i, mut j) = (0, 0);
    while i < rows && j < columns {
        let (range, word) = &tokens[j];
        let step = usize::from(spoken[i] != *word);
        if cost[i][j] == cost[i + 1][j + 1] + step {
            let heard = spoken[i].as_str();
            if step == 1 && PARTICLES.contains(&heard) && PARTICLES.contains(&word.as_str()) {
                let is_capital = written[range.clone()].starts_with(char::is_uppercase);
                let replacement = if is_capital {
                    heard[..1].to_uppercase() + &heard[1..]
                } else {
                    heard.to_owned()
                };
                let start = range.start.wrapping_add_signed(shift);
                let end = range.end.wrapping_add_signed(shift);
                shift += replacement.len() as isize - range.len() as isize;
                result.replace_range(start..end, &replacement);
            }
            i += 1;
            j += 1;
        } else if cost[i][j] == cost[i + 1][j] + 1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    result
}

/// Where the words are; what [`words`] calls a word, apostrophes included.
fn word_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = None;
    for (index, character) in text.char_indices().chain([(text.len(), ' ')]) {
        let is_inside = character.is_alphanumeric() || matches!(character, '\'' | '\u{2019}');
        match start {
            None if is_inside => start = Some(index),
            Some(begin) if !is_inside => {
                ranges.push(begin..index);
                start = None;
            }
            _ => {}
        }
    }
    ranges
}

/// Remove what models wrap around an answer: reasoning blocks, echoed tags,
/// "Here is the corrected text:", quotes and code fences around the whole reply.
pub(crate) fn strip_wrapping(reply: &str) -> String {
    let mut text = reply.trim().to_owned();
    while let Some(start) = text.find("<think>") {
        match text[start..].find("</think>") {
            Some(length) => text.replace_range(start..start + length + "</think>".len(), ""),
            // Reasoning that never finished means there is no answer.
            None => text.truncate(start),
        }
    }
    for tag in [
        "<speech>",
        "</speech>",
        "<context>",
        "</context>",
        "<output>",
        "</output>",
    ] {
        text = text.replace(tag, "");
    }
    let mut text = text.trim();

    if let Some(inner) = text
        .strip_prefix("```")
        .and_then(|rest| rest.strip_suffix("```"))
        .filter(|inner| !inner.contains("```"))
    {
        // Drop the language tag on the opening fence.
        text = inner.split_once('\n').map_or(inner, |(_, body)| body).trim();
    }
    if let Some((first, rest)) = text.split_once('\n') {
        let opening = first.trim().to_lowercase();
        let is_preface = opening.ends_with(':')
            && [
                "here is",
                "here's",
                "here are",
                "sure",
                "certainly",
                "corrected",
                "rewritten",
                "output",
            ]
            .iter()
            .any(|phrase| opening.starts_with(phrase));
        if is_preface && !rest.trim().is_empty() {
            text = rest.trim();
        }
    }
    for (open, close) in [('"', '"'), ('\u{201c}', '\u{201d}')] {
        if let Some(inner) = text
            .strip_prefix(open)
            .and_then(|rest| rest.strip_suffix(close))
            .filter(|inner| !inner.contains(open) && !inner.contains(close))
        {
            text = inner.trim();
        }
    }
    // "[Your Name]" style placeholders are never something the user said.
    text.lines()
        .filter(|line| !is_placeholder(line))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn is_placeholder(line: &str) -> bool {
    let line = line.trim();
    line.len() > 2
        && line.starts_with('[')
        && line.ends_with(']')
        && line[1..line.len() - 1]
            .chars()
            .all(|character| character.is_alphabetic() || character == ' ' || character == '\'')
}

/// Lower-case words. Apostrophes are dropped so "it's" equals "its".
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\'', '\u{2019}'], "")
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn is_filler(word: &str) -> bool {
    matches!(
        word,
        "um" | "umm" | "uh" | "uhh" | "er" | "erm" | "hmm" | "hm" | "mm" | "ah" | "aah" | "eh" | "like"
    )
}

/// The members of `candidates` that nothing in `known` explains.
fn unsupported(candidates: &[String], known: &[String]) -> Vec<String> {
    let joined: Vec<String> = known.windows(2).map(|pair| pair.concat()).collect();
    let known_has_number = known.iter().any(|word| is_number(word));
    let mut missing: Vec<String> = candidates
        .iter()
        .enumerate()
        .filter(|(index, word)| {
            let explained = known.iter().chain(&joined).any(|other| same_word(word, other))
                // "git hub" written as "GitHub", or the other way round.
                || candidates
                    .get(index + 1)
                    .is_some_and(|next| known.contains(&format!("{word}{next}")))
                || (*index > 0 && known.contains(&format!("{}{word}", candidates[index - 1])))
                || (is_number(word) && known_has_number);
            !explained
        })
        .map(|(_, word)| word.clone())
        .collect();
    missing.dedup();
    missing
}

/// Equal, a spelling variant, or a small correction.
fn same_word(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    if left.chars().any(|c| c.is_ascii_digit()) || right.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let (left_bones, right_bones) = (consonants(left), consonants(right));
    if left_bones.len() >= 2 && left_bones == right_bones {
        return true;
    }
    let longest = left.chars().count().max(right.chars().count());
    longest >= 3 && edit_distance(left, right) * 3 <= longest
}

/// Consonant skeleton with interchangeable Roman Urdu spellings merged:
/// `waqt`/`vakt`, `khayal`/`khyaal`, `bohat`/`bahut`.
fn consonants(word: &str) -> String {
    let word = word
        .replace("sh", "S")
        .replace("ch", "C")
        .replace("ph", "f")
        .replace("ck", "k")
        .replace('q', "k")
        .replace('v', "w")
        .replace('x', "ks");
    let mut bones = String::new();
    for character in word.chars() {
        let skip = matches!(character, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h');
        if !skip && !bones.ends_with(character) {
            bones.push(character);
        }
    }
    // A final nasal is written or not: `nahi`/`nahin`, `main`/`mai`.
    if bones.len() > 1 && bones.ends_with('n') {
        bones.pop();
    }
    bones
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, b) in right.iter().enumerate() {
            let substitute = diagonal + usize::from(a != *b);
            diagonal = row[j + 1];
            row[j + 1] = substitute.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[right.len()]
}

const NUMBER_WORDS: &[&str] = &[
    // English
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "thousand",
    "million",
    "billion",
    "half",
    "quarter",
    "dozen",
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "point",
    "double",
    "triple",
    "noon",
    "midnight",
    // Roman Urdu
    "sifar",
    "ek",
    "aik",
    "do",
    "teen",
    "char",
    "chaar",
    "panch",
    "paanch",
    "che",
    "chay",
    "chhe",
    "saat",
    "sat",
    "aath",
    "ath",
    "nau",
    "no",
    "das",
    "dus",
    "gyarah",
    "giyara",
    "barah",
    "bara",
    "terah",
    "tera",
    "chaudah",
    "choda",
    "pandrah",
    "pandra",
    "solah",
    "sola",
    "satrah",
    "satra",
    "atharah",
    "athara",
    "unnees",
    "unees",
    "bees",
    "tees",
    "chalis",
    "chalees",
    "pachas",
    "pachaas",
    "saath",
    "sattar",
    "assi",
    "nabbe",
    "sau",
    "so",
    "hazar",
    "hazaar",
    "lakh",
    "crore",
    "karor",
    "aadha",
    "adha",
    "dedh",
    "derh",
    "dhai",
    "dhaai",
    "sarhe",
    "saarhe",
    "sawa",
    "pone",
    "paune",
    "pehla",
    "pehli",
    "pehle",
    "doosra",
    "doosri",
    "dusra",
    "dusri",
    "teesra",
    "teesri",
];

fn is_number(word: &str) -> bool {
    word.chars().all(|character| character.is_ascii_digit()) || NUMBER_WORDS.contains(&word)
}

/// Digit groups, with separators inside a number removed: `1,500` is `1500`.
fn digit_groups(text: &str) -> Vec<String> {
    let characters: Vec<char> = text.chars().collect();
    let mut groups = Vec::new();
    let mut current = String::new();
    for (index, character) in characters.iter().enumerate() {
        if character.is_ascii_digit() {
            current.push(*character);
            continue;
        }
        let joins_thousands = *character == ','
            && !current.is_empty()
            && characters.get(index + 1).is_some_and(char::is_ascii_digit);
        if !joins_thousands && !current.is_empty() {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

/// A number in `written` that neither the speech nor the context contains.
/// Spoken number words ("teen baje") allow digits, because "3 baje" is right.
fn invented_number(source: &str, written: &str) -> Option<String> {
    let says_numbers = words(source)
        .iter()
        .any(|word| NUMBER_WORDS.contains(&word.as_str()));
    if says_numbers {
        return None;
    }
    numbers_not_said(source, written).into_iter().next()
}

/// Every number in `written` that does not occur in `source`.
pub(crate) fn numbers_not_said(source: &str, written: &str) -> Vec<String> {
    let written_numbers = digit_groups(written);
    if written_numbers.is_empty() {
        return Vec::new();
    }
    let said = digit_groups(source);
    let joined: Vec<String> = said.windows(2).map(|pair| pair.concat()).collect();
    let sums: Vec<String> = said
        .windows(2)
        .filter_map(|pair| {
            let total = pair[0].parse::<u64>().ok()?.checked_add(pair[1].parse().ok()?)?;
            Some(total.to_string())
        })
        .collect();
    // List numbering in the answer is formatting, not a fact.
    let list_markers: Vec<String> = written
        .lines()
        .filter_map(|line| line.trim_start().split_once(['.', ')']))
        .filter(|(marker, _)| {
            marker.len() <= 2 && !marker.is_empty() && marker.chars().all(|c| c.is_ascii_digit())
        })
        .map(|(marker, _)| marker.to_owned())
        .collect();
    let mut missing: Vec<String> = written_numbers
        .into_iter()
        .filter(|number| {
            ![&said, &joined, &sums, &list_markers]
                .iter()
                .any(|known| known.contains(number))
        })
        .collect();
    missing.dedup();
    missing
}

/// An email address or link in `written` that was not given.
fn invented_address(source: &str, written: &str) -> Option<String> {
    let source = source.to_lowercase();
    // "ali at gmail dot com" becoming ali@gmail.com is what the user wants.
    let spelled_out = [" dot ", " at the rate ", " at "]
        .iter()
        .any(|part| source.contains(part));
    written
        .split_whitespace()
        .map(|token| {
            token.trim_matches(|character: char| {
                !character.is_alphanumeric() && character != '/' && character != '@'
            })
        })
        .find(|token| {
            let lower = token.to_lowercase();
            let is_email = lower
                .split_once('@')
                .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
            let is_link = lower.contains("://") || lower.starts_with("www.");
            (is_email || is_link) && !source.contains(&lower) && !spelled_out
        })
        .map(str::to_owned)
}

fn has_non_latin(text: &str) -> bool {
    text.chars()
        .any(|character| character.is_alphabetic() && u32::from(character) >= 0x0370)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPOKEN: &str = "yaar mujhe kal ki meeting ka waqt batana client ne 3 baje bola tha lekin \
                          main sure nahin hoon";

    fn fix(spoken: &str, written: &str) -> Result<String, Rejection> {
        review(ModeKind::Fix, spoken, "", written, true)
    }

    #[test]
    fn punctuation_and_spelling_fixes_pass() {
        let written = "Yaar, mujhe kal ki meeting ka vakt batana. Client ne 3 baje bola tha, lekin \
                       main sure nahi hoon.";
        assert_eq!(fix(SPOKEN, written).unwrap(), written);
    }

    #[test]
    fn exchanged_particles_are_put_back() {
        for (spoken, written, expected) in [
            (
                "pakistan ko aazaadi kab mili",
                "Pakistan ki azadi kab mili?",
                "Pakistan ko azadi kab mili?",
            ),
            (
                "um us ne kaha ke ali ka kaam kal tak ho jaye ga",
                "Us se kaha ke Ali ki kaam kal tak ho jaye ga.",
                "Us ne kaha ke Ali ka kaam kal tak ho jaye ga.",
            ),
            // A repeated word that was cleaned up is not an exchange.
            (
                "kal ki ki meeting ka time",
                "Kal ki meeting ka time.",
                "Kal ki meeting ka time.",
            ),
            ("ko batana hai", "Ki batana hai.", "Ko batana hai."),
        ] {
            assert_eq!(fix(spoken, written).unwrap(), expected);
        }
    }

    #[test]
    fn copying_from_an_example_is_noticed() {
        let examples = [
            Example::new(
                "write to sara that the invoice is attached and she should check the tax part before friday",
                "Hi Sara,\n\nThe invoice is attached. Please check the tax part before Friday.",
            ),
            Example::new(
                "mujhe kal tak ye report chahiye",
                "I need this report by tomorrow.",
            ),
        ];
        let source = "sara ko likho ke invoice attached hai aur friday se pehle check kar le";
        let copied = "Hi Sara,\n\nThe invoice is attached. Please check the tax part before Friday.";
        assert_eq!(copied_from_examples(&examples, source, copied), ["tax", "part"]);
        let good = "Hi Sara,\n\nThe invoice is attached. Please check it before Friday.";
        assert!(copied_from_examples(&examples, source, good).is_empty());
        // "need" and "tomorrow" are translations, not content of the example.
        let translated = "I need the car tomorrow.";
        assert!(copied_from_examples(&examples, "mujhe kal gaari chahiye", translated).is_empty());
    }

    #[test]
    fn answering_the_question_is_rejected() {
        let spoken = "what is the capital of france";
        assert!(matches!(
            fix(
                spoken,
                "The capital of France is Paris, a city known for the Eiffel Tower."
            ),
            Err(Rejection::AddedWords(_) | Rejection::TooLong)
        ));
    }

    #[test]
    fn translating_is_rejected() {
        let written = "Friend, tell me the time of tomorrow's meeting. The client said 3 o'clock but \
                       I am not sure.";
        assert!(matches!(fix(SPOKEN, written), Err(Rejection::AddedWords(_))));
    }

    #[test]
    fn switching_script_is_rejected() {
        assert_eq!(
            fix("mera naam talha hai", "میرا نام طلحہ ہے"),
            Err(Rejection::ScriptChanged)
        );
    }

    #[test]
    fn summarising_is_rejected() {
        assert!(matches!(
            fix(SPOKEN, "Kal ki meeting 3 baje."),
            Err(Rejection::DroppedWords(_))
        ));
    }

    #[test]
    fn fillers_and_repeats_may_go() {
        assert!(fix(
            "um so so I think uh we should we should ship it today",
            "So I think we should ship it today."
        )
        .is_ok());
    }

    #[test]
    fn joined_and_split_words_match() {
        assert!(fix(
            "git hub pe pull request bana do",
            "GitHub pe pull request bana do."
        )
        .is_ok());
        assert!(fix("whatsapp par message karo", "Whats App par message karo.").is_ok());
    }

    #[test]
    fn numbers_must_have_been_said() {
        let check = |spoken: &str, written: &str| review(ModeKind::Rewrite, spoken, "", written, true);
        assert!(check("price is 1500 rupees", "The price is Rs 1,500.").is_ok());
        assert!(check("teen baje milte hain", "Let us meet at 3.").is_ok());
        assert_eq!(
            check("price bohat zyada hai", "The price of 5000 is too high."),
            Err(Rejection::InventedNumber("5000".into()))
        );
        assert!(check("first rust then cargo", "1. Rust\n2. Cargo").is_ok());
        assert!(
            check("rust phir cargo", "1. Rust\n2. Cargo").is_ok(),
            "list numbering"
        );
    }

    #[test]
    fn addresses_must_have_been_said() {
        let check = |spoken: &str, written: &str| review(ModeKind::Rewrite, spoken, "", written, true);
        assert!(matches!(
            check("ali ko email bhej do", "Send it to ali@example.com"),
            Err(Rejection::InventedAddress(_))
        ));
        assert!(check("ali at gmail dot com pe bhejo", "ali@gmail.com pe bhejo").is_ok());
    }

    #[test]
    fn wrapping_is_removed() {
        let clean = |reply: &str| review(ModeKind::Rewrite, "kal milte hain", "", reply, true).unwrap();
        assert_eq!(clean("<think>hmm</think>\nKal milte hain."), "Kal milte hain.");
        assert_eq!(
            clean("Here is the corrected text:\nKal milte hain."),
            "Kal milte hain."
        );
        assert_eq!(clean("\"Kal milte hain.\""), "Kal milte hain.");
        assert_eq!(clean("```text\nKal milte hain.\n```"), "Kal milte hain.");
        assert_eq!(clean("Kal milte hain.\n\n[Your Name]"), "Kal milte hain.");
        assert!(review(ModeKind::Fix, "x", "", "<think>never ends", true).is_err());
    }

    #[test]
    fn strict_off_only_cleans_up() {
        let reply = review(
            ModeKind::Fix,
            "salam",
            "",
            "A completely different text 42",
            false,
        );
        assert_eq!(reply.unwrap(), "A completely different text 42");
    }
}
