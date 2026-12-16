//! Turning raw Whisper output into draft text (spoken commands, noise cleanup)
//! and into game chat lines (channel words, length limit).

use regex::Regex;
use std::sync::LazyLock;

/// What a transcribed clip means for the draft.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Add this text to the draft.
    Append(String),
    /// The clip was "scratch that": remove the previous chunk.
    Undo,
    /// Nothing worth keeping (silence, noise markers).
    Nothing,
}

// Whisper adds its own punctuation around spoken commands, so swallow it. The
// period *before* "new paragraph" is kept: it ends the previous sentence.
static NEW_PARAGRAPH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[\s,]*\bnew paragraph\b[\s,.!?]*").unwrap());
static NEW_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[\s,]*\bnew line\b[\s,.!?]*").unwrap());
static SCRATCH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\W*(scratch that|delete that|undo that)\W*$").unwrap());
// Non-speech markers Whisper emits for silence or background sound:
// [BLANK_AUDIO], (music), [ Silence ], *coughs* ...
static NOISE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\([^)]*\)|\*[^*]*\*").unwrap());

pub fn process(raw: &str) -> Outcome {
    let text = NOISE.replace_all(raw, "");
    let text = text.trim();
    if text.is_empty() || !text.chars().any(char::is_alphanumeric) {
        return Outcome::Nothing;
    }
    if SCRATCH.is_match(text) {
        return Outcome::Undo;
    }
    let text = NEW_PARAGRAPH.replace_all(text, "\n\n");
    let text = NEW_LINE.replace_all(&text, "\n");
    Outcome::Append(text.into_owned())
}

/// The most a chat message can hold. WoW's chat box stops at 255 bytes.
pub const CHAT_LIMIT: usize = 255;

/// Spoken channel words and the chat command each one becomes.
const CHANNELS: &[(&str, &str)] = &[
    ("guild", "/g"),
    ("officer", "/o"),
    ("party", "/p"),
    ("raid", "/raid"),
    ("say", "/s"),
    ("yell", "/y"),
    ("reply", "/r"),
];

static CHANNEL: LazyLock<Regex> = LazyLock::new(|| {
    let words = CHANNELS.iter().map(|(w, _)| *w).collect::<Vec<_>>().join("|");
    Regex::new(&format!(r"(?i)^({words})\b[\s,.:;!?-]*(.*)$")).unwrap()
});
static WHISPER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:whisper|tell)[\s,]+(\w+)\b[\s,.:;!?-]*(.*)$").unwrap());

/// Turns dictated text into chat messages: one line each, the channel word (if
/// on) turned into its chat command, and split to fit the chat box. Each part
/// gets the channel command, so a long message stays in its channel.
pub fn chat_lines(text: &str, channel_words: bool) -> Vec<String> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (prefix, body) = match channel_words.then(|| channel(&flat)).flatten() {
        Some((prefix, body)) => (format!("{prefix} "), body),
        None => (String::new(), flat),
    };
    split_at_words(&body, CHAT_LIMIT - prefix.len())
        .into_iter()
        .map(|part| format!("{prefix}{part}"))
        .collect()
}

/// "Guild, anyone up for a dungeon?" -> ("/g", "Anyone up for a dungeon?").
/// None if the text doesn't start with a channel word, or there's nothing after it.
fn channel(text: &str) -> Option<(String, String)> {
    let (command, rest) = if let Some(c) = WHISPER.captures(text) {
        (format!("/w {}", capitalize(&c[1])), c[2].to_owned())
    } else {
        let c = CHANNEL.captures(text)?;
        let word = c[1].to_lowercase();
        let (_, command) = CHANNELS.iter().find(|(w, _)| *w == word)?;
        (command.to_string(), c[2].to_owned())
    };
    (!rest.trim().is_empty()).then(|| (command, capitalize(rest.trim())))
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Splits `text` into parts of at most `limit` bytes, breaking between words
/// where it can.
fn split_at_words(text: &str, limit: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = text.trim();
    while rest.len() > limit {
        let mut cut = limit;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        // Break at the last space that fits; a single huge "word" gets cut.
        let cut = rest[..=cut].rfind(' ').filter(|&i| i > 0).unwrap_or(cut);
        parts.push(rest[..cut].trim_end().to_owned());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        parts.push(rest.to_owned());
    }
    parts
}

/// Replaces characters a US keyboard can't type with the closest ASCII
/// ("café" -> "cafe", curly quotes -> straight) and drops the rest.
pub fn ascii_fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c);
            continue;
        }
        let folded = match c {
            '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' => "'",
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => "\"",
            '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
            '\u{2026}' => "...",
            '\u{00A0}' | '\u{2000}'..='\u{200A}' => " ",
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
            'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' => "A",
            'ç' | 'ć' | 'č' => "c",
            'Ç' | 'Ć' | 'Č' => "C",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' => "e",
            'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ę' => "E",
            'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
            'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' => "I",
            'ñ' | 'ń' => "n",
            'Ñ' | 'Ń' => "N",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' => "O",
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
            'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ū' => "U",
            'ý' | 'ÿ' => "y",
            'Ý' => "Y",
            'ß' => "ss",
            'æ' => "ae",
            'Æ' => "AE",
            'œ' => "oe",
            'Œ' => "OE",
            'ł' => "l",
            'Ł' => "L",
            'ś' | 'š' => "s",
            'Ś' | 'Š' => "S",
            'ź' | 'ż' | 'ž' => "z",
            'Ź' | 'Ż' | 'Ž' => "Z",
            _ => "",
        };
        out.push_str(folded);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append(s: &str) -> Outcome {
        Outcome::Append(s.into())
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(process(" Hello world. "), append("Hello world."));
    }

    #[test]
    fn new_paragraph_keeps_the_sentence_end() {
        assert_eq!(
            process("Sleep matters. New paragraph. In section two, we discuss it."),
            append("Sleep matters.\n\nIn section two, we discuss it.")
        );
        assert_eq!(process("first, new line, second"), append("first\nsecond"));
    }

    #[test]
    fn scratch_that_only_on_its_own() {
        assert_eq!(process("Scratch that."), Outcome::Undo);
        assert_eq!(process("delete that!"), Outcome::Undo);
        assert_eq!(
            process("Scratch that idea about mice."),
            append("Scratch that idea about mice.")
        );
    }

    #[test]
    fn noise_markers_are_dropped() {
        assert_eq!(process("[BLANK_AUDIO]"), Outcome::Nothing);
        assert_eq!(process(" (music) "), Outcome::Nothing);
        assert_eq!(process("..."), Outcome::Nothing);
        assert_eq!(process("Hello [BLANK_AUDIO] there"), append("Hello  there"));
    }

    #[test]
    fn chat_lines_are_one_line() {
        assert_eq!(chat_lines("Hi all.\n\nOn my way", false), ["Hi all. On my way"]);
    }

    #[test]
    fn channel_words() {
        assert_eq!(chat_lines("Guild, anyone up for a dungeon?", true), ["/g Anyone up for a dungeon?"]);
        assert_eq!(chat_lines("party: pull in five", true), ["/p Pull in five"]);
        assert_eq!(chat_lines("Raid. Wipe it.", true), ["/raid Wipe it."]);
        assert_eq!(chat_lines("Whisper bob, are you coming?", true), ["/w Bob Are you coming?"]);
        assert_eq!(chat_lines("Tell Thrall hi", true), ["/w Thrall Hi"]);
    }

    #[test]
    fn channel_words_need_a_message_and_a_whole_word() {
        assert_eq!(chat_lines("Guild!", true), ["Guild!"]);
        assert_eq!(chat_lines("Partying tonight", true), ["Partying tonight"]);
        assert_eq!(chat_lines("I said party, not raid", true), ["I said party, not raid"]);
    }

    #[test]
    fn channel_words_can_be_off() {
        assert_eq!(chat_lines("Guild, hello", false), ["Guild, hello"]);
    }

    #[test]
    fn long_messages_split_between_words_and_keep_the_channel() {
        let long = format!("guild {}", "word ".repeat(80));
        let lines = chat_lines(&long, true);
        assert_eq!(lines.len(), 2);
        for line in &lines {
            assert!(line.starts_with("/g "), "{line}");
            assert!(line.len() <= CHAT_LIMIT);
            assert!(!line.ends_with(' '));
        }
        assert_eq!(lines.join(" ").to_lowercase().matches("word").count(), 80);
    }

    #[test]
    fn huge_words_still_split() {
        let lines = chat_lines(&"a".repeat(600), false);
        assert_eq!(lines.iter().map(String::len).collect::<Vec<_>>(), [255, 255, 90]);
    }

    #[test]
    fn ascii_fold_keeps_meaning() {
        assert_eq!(ascii_fold("Café — “it’s” fine…"), "Cafe - \"it's\" fine...");
        assert_eq!(ascii_fold("Grüße 日本"), "Grusse ");
    }
}
