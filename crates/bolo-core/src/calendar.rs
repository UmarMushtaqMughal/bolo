//! Weekdays and months in Roman Urdu.
//!
//! Small language models do not know them well: "saumwar ko" became tomorrow and
//! "jumme tak" nothing at all. So Bolo puts in the English names itself wherever
//! a text is translated anyway.

/// English names with their certain Urdu words. Not May, which is also a verb.
const NAMES: &[(&str, &[&str])] = &[
    ("Monday", &["somwar", "somwaar", "saumwar", "somvar", "somvaar"]),
    ("Tuesday", &["mangal", "mangalwar"]),
    ("Wednesday", &["budh", "budhwar"]),
    ("Thursday", &["jumerat", "jumeraat", "jumairat", "jumayrat"]),
    (
        "Friday",
        &[
            "juma", "jumah", "jumay", "jume", "jumma", "jummah", "jummay", "jumme", "jummi",
        ],
    ),
    ("Saturday", &["sanichar", "shaniwar", "shanivar"]),
    ("Sunday", &["itwar", "itwaar", "itvar"]),
    ("January", &["janwari", "janvari"]),
    ("February", &["farwari", "farvari"]),
    ("March", &[]),
    ("April", &["aprail"]),
    ("June", &["joon"]),
    ("July", &["julai"]),
    ("August", &["agast"]),
    ("September", &["sitambar"]),
    ("October", &["aktobar", "aktoobar"]),
    ("November", &["nawambar", "navambar"]),
    ("December", &["disambar"]),
];
/// Words that are a day only now and then: "peer ko" is on Monday, a peer review
/// is not, and "hafte" is mostly a week.
const SOMETIMES: &[(&str, &[&str])] = &[
    ("Monday", &["peer", "pir"]),
    ("Saturday", &["hafta", "hafte", "haftay"]),
];

fn names(word: &str) -> impl Iterator<Item = &'static str> + '_ {
    NAMES
        .iter()
        .chain(SOMETIMES)
        .filter(move |(english, urdu)| english.eq_ignore_ascii_case(word) || urdu.contains(&word))
        .map(|(english, _)| *english)
}

/// Weekdays and months in `written` that were not said: "dus tareekh" is not
/// October 10. Both are lower-case words.
pub fn not_said(said: &[String], written: &[String]) -> Vec<&'static str> {
    let mut found: Vec<&str> = written
        .iter()
        .flat_map(|word| names(word))
        .filter(|name| !said.iter().any(|other| names(other).any(|meant| meant == *name)))
        .collect();
    found.dedup();
    found
}

/// The same text with English names for the days and months.
pub fn to_english(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let bare = |word: &str| {
        word.trim_matches(|character: char| !character.is_alphanumeric())
            .to_lowercase()
    };
    let mut result = String::with_capacity(text.len());
    let mut copied = 0;
    for (index, word) in words.iter().enumerate() {
        let before = index.checked_sub(1).map(|index| bare(words[index]));
        let after = words.get(index + 1).map(|word| bare(word));
        let name = bare(word);
        let Some(english) = english_name(before.as_deref(), &name, after.as_deref()) else {
            continue;
        };
        // Punctuation around the word stays.
        let at = word.as_ptr() as usize - text.as_ptr() as usize;
        let begins = at + word.find(char::is_alphanumeric).unwrap_or(0);
        let ends = at
            + word
                .trim_end_matches(|character: char| !character.is_alphanumeric())
                .len();
        result.push_str(&text[copied..begins]);
        result.push_str(english);
        copied = ends;
    }
    result.push_str(&text[copied..]);
    result
}

fn english_name(before: Option<&str>, word: &str, after: Option<&str>) -> Option<&'static str> {
    let find = |table: &[(&'static str, &[&str])]| {
        table
            .iter()
            .find(|(_, urdu)| urdu.contains(&word))
            .map(|(english, _)| *english)
    };
    let certain = find(NAMES);
    if certain.is_some() {
        return certain;
    }
    let name = find(SOMETIMES)?;
    let is_day = match name {
        "Monday" => matches!(
            after,
            Some("ko" | "tak" | "ka" | "ke" | "ki" | "se" | "subah" | "sham" | "shaam")
        ),
        // "agle hafte ko" is next week.
        _ => {
            after == Some("ko")
                && !matches!(
                    before,
                    Some(
                        "agle"
                            | "pichle"
                            | "is"
                            | "iss"
                            | "us"
                            | "uss"
                            | "har"
                            | "pure"
                            | "poore"
                            | "ek"
                            | "aik"
                    )
                )
        }
    };
    is_day.then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn days_and_months_get_their_english_names() {
        for (spoken, expected) in [
            (
                "agli meeting saumwar ko 10 baje hogi",
                "agli meeting Monday ko 10 baje hogi",
            ),
            (
                "battery ka kaam main Jumme, ya itwar tak khatam kar dungi.",
                "battery ka kaam main Friday, ya Sunday tak khatam kar dungi.",
            ),
            ("peer ko milte hain", "Monday ko milte hain"),
            ("hafte ko chutti hai", "Saturday ko chutti hai"),
            (
                "\u{201c}budh\u{201d} 5 sitambar",
                "\u{201c}Wednesday\u{201d} 5 September",
            ),
        ] {
            assert_eq!(to_english(spoken), expected);
        }
        for text in [
            "peer review abhi baqi hai",
            "agle hafte ko dekhte hain",
            "do hafte lagein ge",
            "report kal tak bhej dena",
            "",
        ] {
            assert_eq!(to_english(text), text);
        }
    }

    #[test]
    fn days_nobody_said_are_found() {
        let said = words("demo jumme ko hai aur report peer tak");
        assert!(not_said(&said, &words("The demo is on friday , the report due on monday")).is_empty());
        assert_eq!(
            not_said(&said, &words("the demo is on tuesday tuesday in october")),
            ["Tuesday", "October"]
        );
    }
}
