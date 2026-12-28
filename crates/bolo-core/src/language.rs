//! Tells Roman Urdu from English by the small words, which are never borrowed.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    RomanUrdu,
    English,
    /// "please report bhej do before lunch"
    Mixed,
}

/// Words with the same spelling in both, such as "is", "to", "me" and "the", are
/// in neither list.
const ROMAN_URDU: &[&str] = &[
    "aaj", "aap", "abhi", "acha", "agar", "ap", "apna", "apne", "apni", "aur", "baad", "bhai", "bhi",
    "bohat", "chahiye", "dein", "dena", "dono", "gaya", "gaye", "gayi", "hai", "hain", "hi", "ho", "hoga",
    "hogi", "hoon", "hua", "hue", "hui", "hum", "hun", "jab", "jaye", "jo", "ka", "kab", "kahan", "kaise",
    "kal", "kar", "karna", "karo", "kaun", "ke", "ki", "kisi", "kiya", "ko", "koi", "kuch", "kya", "kyun",
    "lekin", "liye", "magar", "mat", "mein", "mera", "mere", "meri", "mujhe", "nahi", "nahin", "ne", "par",
    "pe", "pehle", "phir", "raha", "rahe", "rahi", "sab", "saath", "sath", "se", "sirf", "tak", "tha", "thi",
    "tum", "wala", "wale", "wali", "warna", "wo", "woh", "ya", "yaar", "ye", "yeh", "zyada",
];
const ENGLISH: &[&str] = &[
    "a", "about", "after", "all", "am", "an", "and", "are", "as", "at", "be", "because", "been", "before",
    "but", "by", "can", "could", "did", "does", "for", "from", "had", "has", "have", "he", "her", "his",
    "how", "i", "if", "it", "its", "my", "no", "not", "now", "of", "on", "or", "our", "please", "she",
    "should", "that", "the", "their", "them", "then", "there", "they", "this", "was", "we", "were", "what",
    "when", "which", "who", "will", "with", "would", "you", "your",
];

/// `None` for a text without such words, or in another script.
pub fn of(text: &str) -> Option<Language> {
    let (mut urdu, mut english) = (0, 0);
    for word in text.split(|character: char| !character.is_alphanumeric()) {
        let word = word.to_lowercase();
        urdu += usize::from(ROMAN_URDU.contains(&word.as_str()));
        english += usize::from(ENGLISH.contains(&word.as_str()));
    }
    match (urdu, english) {
        (0, 0) => None,
        _ if urdu >= english * 3 => Some(Language::RomanUrdu),
        _ if english >= urdu * 3 => Some(Language::English),
        _ => Some(Language::Mixed),
    }
}

/// Whether `written` is a translation of `spoken`.
pub fn is_translated(spoken: &str, written: &str) -> bool {
    matches!(
        (of(spoken), of(written)),
        (Some(Language::RomanUrdu), Some(Language::English))
            | (Some(Language::English), Some(Language::RomanUrdu))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_words_give_the_language_away() {
        for (text, language) in [
            ("mujhe ye design pasand nahi aaya", Some(Language::RomanUrdu)),
            (
                "client ne payment nahi ki is liye kaam rok do",
                Some(Language::RomanUrdu),
            ),
            ("I did not like this design.", Some(Language::English)),
            ("please send me the report by monday", Some(Language::English)),
            (
                "please send the report abhi aur phir call karo",
                Some(Language::Mixed),
            ),
            ("PostgreSQL 17", None),
            ("کل ملتے ہیں", None),
        ] {
            assert_eq!(of(text), language, "{text}");
        }
        assert!(is_translated(
            "mujhe ye design pasand nahi aaya",
            "I am not a designer."
        ));
        assert!(!is_translated(
            "kal ka demo cancel hai",
            "Kal ka demo cancel hai.\n\nThank you."
        ));
    }
}
