//! Names and jargon the models should spell your way, and exact replacements.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Replacement {
    /// What was heard.
    pub from: String,
    /// What to write. `\n` is a line break.
    pub to: String,
    #[serde(default)]
    pub match_case: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Vocabulary {
    /// Preferred spellings: names, products, technical terms.
    pub terms: Vec<String>,
    /// Applied to every mode, in order of length, longest first.
    pub replacements: Vec<Replacement>,
}

impl Default for Vocabulary {
    fn default() -> Self {
        let rule = |from: &str, to: &str| Replacement {
            from: from.into(),
            to: to.into(),
            match_case: false,
        };
        Self {
            terms: Vec::new(),
            replacements: vec![
                rule("new line", "\\n"),
                rule("nayi line", "\\n"),
                rule("new paragraph", "\\n\\n"),
            ],
        }
    }
}

impl Vocabulary {
    /// Apply the replacement rules to `text`.
    ///
    /// Rules match whole words, so "cat" never changes "category". Replaced
    /// text is not scanned again, so rules cannot trigger each other.
    pub fn apply(&self, text: &str) -> String {
        let mut rules: Vec<(Vec<char>, &Replacement)> = self
            .replacements
            .iter()
            .filter(|rule| !rule.from.trim().is_empty())
            .map(|rule| (fold(rule.from.trim(), rule.match_case), rule))
            .collect();
        if rules.is_empty() || text.is_empty() {
            return text.to_owned();
        }
        rules.sort_by_key(|(from, _)| std::cmp::Reverse(from.len()));

        let source: Vec<char> = text.chars().collect();
        let folded = fold(text, false);
        let mut output = String::with_capacity(text.len());
        let mut position = 0;
        while position < source.len() {
            let at_word_start = position == 0 || !is_word(source[position - 1]);
            let hit = rules.iter().find(|(from, rule)| {
                let end = position + from.len();
                let haystack = if rule.match_case { &source } else { &folded };
                let starts_with_word = from.first().copied().is_some_and(is_word);
                let ends_with_word = from.last().copied().is_some_and(is_word);
                end <= source.len()
                    && haystack[position..end] == from[..]
                    && (at_word_start || !starts_with_word)
                    && (end == source.len() || !is_word(source[end]) || !ends_with_word)
            });
            match hit {
                Some((from, rule)) => {
                    push_replacement(&mut output, &unescape(&rule.to));
                    position += from.len();
                    // "new line" swallows the space that followed it.
                    while output.ends_with('\n') && source.get(position).is_some_and(|next| *next == ' ') {
                        position += 1;
                    }
                }
                None => {
                    output.push(source[position]);
                    position += 1;
                }
            }
        }
        output
    }

    /// Terms as a spelling hint for the speech model, within its prompt budget.
    pub fn speech_hint(&self) -> Option<String> {
        const MAX_CHARACTERS: usize = 400;
        let mut hint = String::new();
        for term in self.terms.iter().map(|term| term.trim()) {
            if term.is_empty() || hint.len() + term.len() + 2 > MAX_CHARACTERS {
                continue;
            }
            if !hint.is_empty() {
                hint.push_str(", ");
            }
            hint.push_str(term);
        }
        (!hint.is_empty()).then_some(hint)
    }
}

/// Lower-case one character at a time so indices match the original text.
fn fold(text: &str, match_case: bool) -> Vec<char> {
    text.chars()
        .map(|character| {
            if match_case {
                character
            } else {
                character.to_lowercase().next().unwrap_or(character)
            }
        })
        .collect()
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn unescape(text: &str) -> String {
    text.replace("\\n", "\n").replace("\\t", "\t")
}

/// A line break replaces the space before it.
fn push_replacement(output: &mut String, replacement: &str) {
    if replacement.starts_with('\n') {
        output.truncate(output.trim_end_matches(' ').len());
    }
    output.push_str(replacement);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocabulary(rules: &[(&str, &str)]) -> Vocabulary {
        Vocabulary {
            terms: Vec::new(),
            replacements: rules
                .iter()
                .map(|(from, to)| Replacement {
                    from: (*from).into(),
                    to: (*to).into(),
                    match_case: false,
                })
                .collect(),
        }
    }

    #[test]
    fn whole_words_only_and_any_case() {
        let rules = vocabulary(&[("cat", "dog"), ("cargo dot toml", "Cargo.toml")]);
        assert_eq!(rules.apply("Cat category cat."), "dog category dog.");
        assert_eq!(
            rules.apply("open Cargo dot TOML please"),
            "open Cargo.toml please"
        );
    }

    #[test]
    fn longer_rules_win_and_results_are_not_rescanned() {
        let rules = vocabulary(&[
            ("talha", "Talha"),
            ("talha khalid", "Talha Khalid"),
            ("Khalid", "X"),
        ]);
        assert_eq!(rules.apply("talha khalid aur talha"), "Talha Khalid aur Talha");
    }

    #[test]
    fn spoken_line_breaks_take_the_spaces_with_them() {
        let text = Vocabulary::default().apply("pehli baat new line doosri baat nayi line teesri");
        assert_eq!(text, "pehli baat\ndoosri baat\nteesri");
    }

    #[test]
    fn symbols_and_urdu_script_are_supported() {
        let rules = vocabulary(&[("c++", "C++"), ("پاکستان", "Pakistan")]);
        assert_eq!(rules.apply("c++ code in پاکستان"), "C++ code in Pakistan");
    }

    #[test]
    fn characters_that_change_length_in_lowercase_do_not_shift_matches() {
        let rules = vocabulary(&[("bolo", "Bolo")]);
        assert_eq!(rules.apply("İİ bolo"), "İİ Bolo");
    }

    #[test]
    fn hints_respect_the_prompt_budget() {
        let vocabulary = Vocabulary {
            terms: vec!["Biosim".into(), " ".into(), "x".repeat(500), "Rajpoot".into()],
            replacements: Vec::new(),
        };
        assert_eq!(vocabulary.speech_hint().unwrap(), "Biosim, Rajpoot");
    }
}
