use std::ops::Range;

use unicode_bidi::{BidiClass, bidi_class};
use unicode_segmentation::UnicodeSegmentation as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CharacterKind {
    Word,
    Whitespace,
    Newline,
    Other,
}

impl From<char> for CharacterKind {
    fn from(character: char) -> Self {
        if is_word_character(character) {
            Self::Word
        } else if matches!(character, '\n' | '\r') {
            Self::Newline
        } else if character.is_whitespace() {
            Self::Whitespace
        } else {
            Self::Other
        }
    }
}

/// Scripts are listed one by one rather than taken from `char::is_alphanumeric`,
/// which would also join runs of CJK ideographs that have no spaces to break on.
fn is_word_character(character: char) -> bool {
    character == '_'
        || character.is_ascii_alphanumeric()
        || matches!(character, '\u{00C0}'..='\u{024F}' | '\u{0400}'..='\u{04FF}' | '\u{1E00}'..='\u{1EFF}' | '\u{0300}'..='\u{036F}')
        || is_hebrew_or_arabic_word_character(character)
        || is_greek_word_character(character)
        || is_indic_or_southeast_asian_word_character(character)
        || is_other_spaced_script_word_character(character)
        // Hangul jamo, compatibility jamo and syllables. Korean separates words with spaces.
        || matches!(character, '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7A3}')
}

/// Letters, digits and combining marks (niqqud, harakat) of the Hebrew and Arabic
/// blocks. Their punctuation and symbols, such as `،` and `؟`, still break words.
fn is_hebrew_or_arabic_word_character(character: char) -> bool {
    matches!(
        character,
        '\u{0590}'..='\u{05FF}' // Hebrew
            | '\u{0600}'..='\u{06FF}' // Arabic
            | '\u{0750}'..='\u{077F}' // Arabic Supplement
            | '\u{0870}'..='\u{08FF}' // Arabic Extended-B, Arabic Extended-A
            | '\u{FB1D}'..='\u{FB4F}' // Hebrew presentation forms
            | '\u{FB50}'..='\u{FDFF}' // Arabic Presentation Forms-A
            | '\u{FE70}'..='\u{FEFF}' // Arabic Presentation Forms-B
            | '\u{10EC0}'..='\u{10EFF}' // Arabic Extended-C
    ) && (character.is_alphanumeric() || bidi_class(character) == BidiClass::NSM)
}

/// Letters, digits and combining marks of the Greek and Greek Extended blocks.
/// Their punctuation, such as the Greek question mark `;`, still breaks words.
fn is_greek_word_character(character: char) -> bool {
    matches!(character, '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}')
        && (character.is_alphanumeric() || bidi_class(character) == BidiClass::NSM)
}

fn is_indic_or_southeast_asian_word_character(character: char) -> bool {
    matches!(
        character,
        '\u{0900}'..='\u{0EFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}'
    ) && character.is_alphanumeric()
}

fn is_other_spaced_script_word_character(character: char) -> bool {
    matches!(
        character,
        '\u{0500}'..='\u{058F}'
            | '\u{0700}'..='\u{074F}'
            | '\u{0780}'..='\u{086F}'
            | '\u{10A0}'..='\u{10FF}'
            | '\u{1200}'..='\u{13FF}'
            | '\u{1C90}'..='\u{1CBF}'
    ) && (character.is_alphanumeric() || bidi_class(character) == BidiClass::NSM)
}

pub(crate) fn word_range_from_chars(
    offset: usize,
    character: char,
    previous: impl Iterator<Item = char>,
    following: impl Iterator<Item = char>,
) -> Range<usize> {
    const MAX_FLANK_CHARS: usize = 128;

    let mut before: Vec<char> = previous.take(MAX_FLANK_CHARS + 1).collect();
    before.reverse();
    let after: Vec<char> = following.take(MAX_FLANK_CHARS + 1).collect();
    let text: String = before.iter().chain([&character]).chain(&after).collect();
    let clicked: usize = before.iter().map(|character| character.len_utf8()).sum();
    let text_start = offset - clicked;

    let clusters: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
    let clicked_ix = clusters.partition_point(|(start, _)| *start <= clicked) - 1;
    let kind = |ix: usize| CharacterKind::from(clusters[ix].1.chars().next().unwrap_or_default());
    let connects = |ix: usize| {
        matches!(
            kind(clicked_ix),
            CharacterKind::Word | CharacterKind::Whitespace
        ) && kind(ix) == kind(clicked_ix)
    };
    let first_whole = usize::from(before.len() > MAX_FLANK_CHARS);
    let last_whole = clusters.len() - usize::from(after.len() > MAX_FLANK_CHARS);
    let first_ix = (first_whole..clicked_ix)
        .rev()
        .take_while(|ix| connects(*ix))
        .last()
        .unwrap_or(clicked_ix);
    let last_ix = (clicked_ix + 1..last_whole)
        .take_while(|ix| connects(*ix))
        .last()
        .unwrap_or(clicked_ix);
    let (start, _) = clusters[first_ix];
    let (last_start, last_cluster) = clusters[last_ix];
    text_start + start..text_start + last_start + last_cluster.len()
}

pub fn word_range_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let mut offset = clip_offset_left(text, offset);
    if offset == text.len() {
        // A click past the last character, as on a Latin word or number that
        // ends a right-to-left paragraph, selects the word ending there.
        let last = text
            .chars()
            .next_back()
            .filter(|c| !matches!(c, '\n' | '\r'))?;
        offset -= last.len_utf8();
    }
    let character = text[offset..].chars().next()?;
    let end = offset + character.len_utf8();
    Some(word_range_from_chars(
        offset,
        character,
        text[..offset].chars().rev(),
        text[end..].chars(),
    ))
}

pub(crate) fn line_range_at(text: &str, offset: usize) -> Range<usize> {
    let offset = clip_offset_left(text, offset);
    let start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    let end = text[offset..]
        .find('\n')
        .map_or(text.len(), |newline| offset + newline);
    start..end
}

fn clip_offset_left(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
pub(crate) mod tests {
    use super::word_range_at;

    /// The text, where a double-click lands (at the start of the first match, or
    /// at the end of the text for `None`), and the word it selects.
    pub(crate) const RTL_WORD_CASES: &[(&str, Option<&str>, Option<&str>)] = &[
        ("مرحبا بالعالم", Some("حبا"), Some("مرحبا")),
        ("مرحبا بالعالم", Some("بالعالم"), Some("بالعالم")),
        ("قَالَ مُحَمَّدٌ", Some("حَمَّدٌ"), Some("مُحَمَّدٌ")),
        ("قَالَ مُحَمَّدٌ", Some("\u{064F}"), Some("مُحَمَّدٌ")),
        ("שלום עולם", Some("לום"), Some("שלום")),
        ("שָׁלוֹם עוֹלָם", Some("וֹלָם"), Some("עוֹלָם")),
        ("مرحبا، كيف حالك؟", Some("حبا"), Some("مرحبا")),
        ("مرحبا، كيف حالك؟", Some("،"), Some("،")),
        ("مرحبا، كيف حالك؟", Some("حالك"), Some("حالك")),
        ("العام ٢٠٢٦", Some("٢٠"), Some("٢٠٢٦")),
        ("Hello مرحبا world", Some("مرحبا"), Some("مرحبا")),
        ("Hello مرحبا world", Some("world"), Some("world")),
        ("Hello שלום, world", Some("שלום"), Some("שלום")),
        ("تجربة اللغة العربية 2026", None, Some("2026")),
        ("مرحبا GPUI", None, Some("GPUI")),
        ("שלום עולם", None, Some("עולם")),
        ("hello ", None, Some(" ")),
        ("", None, None),
        ("مرحبا\n", None, None),
        ("مرحبا\r\n", None, None),
    ];

    #[test]
    fn test_word_range_at_rtl() {
        for &(text, clicked, expected) in RTL_WORD_CASES {
            let offset = clicked.map_or(text.len(), |clicked| text.find(clicked).unwrap());
            let actual = word_range_at(text, offset).map(|range| &text[range]);
            assert_eq!(actual, expected, "{text:?} at {offset}");
        }
    }

    #[test]
    fn test_word_range_at_hangul() {
        // Syllables, compatibility jamo, and conjoining jamo as in NFD text.
        let nfd = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}";
        let text = format!("GPUI 안녕하세요, ㅋㅋㅋ {nfd}");
        for (clicked, expected) in [("녕하", "안녕하세요"), ("ㅋ", "ㅋㅋㅋ"), ("\u{1161}", nfd)]
        {
            let offset = text.find(clicked).unwrap();
            let actual = word_range_at(&text, offset).map(|range| &text[range]);
            assert_eq!(actual, Some(expected), "offset {offset}");
        }
    }

    #[test]
    fn test_word_range_at_keeps_grapheme_clusters_whole() {
        let long_thai = "ที่".repeat(100);
        for (text, clicked, expected) in [
            ("ที่นี่ GPUI", "ท", "ที่นี่"),
            ("ที่นี่ GPUI", "\u{0E48}", "ที่นี่"),
            ("ສະບາຍດີ GPUI", "ບ", "ສະບາຍດີ"),
            ("नमस्ते। दुनिया", "स", "नमस्ते"),
            ("ភាសាខ្មែរ GPUI", "ស", "ភាសាខ្មែរ"),
            ("او می\u{200C}خواهم.", "می", "می\u{200C}خواهم"),
            ("او می\u{200C}خواهم.", "خواهم", "می\u{200C}خواهم"),
            ("Բարեւ աշխարհ", "րեւ", "Բարեւ"),
            ("გამარჯობა მსოფლიო", "არჯ", "გამარჯობა"),
            ("a 👩\u{200D}💻 b", "💻", "👩\u{200D}💻"),
            ("かか\u{3099}か", "か\u{3099}", "か\u{3099}"),
            (long_thai.as_str(), "ท", &long_thai[..43 * "ที่".len()]),
        ] {
            let offset = text.find(clicked).unwrap();
            let actual = word_range_at(text, offset).map(|range| &text[range]);
            assert_eq!(actual, Some(expected), "{text:?} at {offset}");
        }
    }

    #[test]
    fn test_word_range_at_greek() {
        for (text, clicked, expected) in [
            ("Ελληνικά είναι ωραία", "λλην", "Ελληνικά"),
            ("Ελληνικά είναι ωραία", "ραί", "ωραία"),
            // Polytonic Greek in the Greek Extended block.
            ("Ἑλληνικὴ γλῶσσα", "λλην", "Ἑλληνικὴ"),
            // The Greek question mark is punctuation, not part of the word.
            ("κάνεις\u{037E} ναι", "άνε", "κάνεις"),
        ] {
            let offset = text.find(clicked).unwrap();
            let actual = word_range_at(text, offset).map(|range| &text[range]);
            assert_eq!(actual, Some(expected), "{text:?} at {offset}");
        }
    }
}
