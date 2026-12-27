//! What a voice says of a reply and when (the text half of `read-aloud.ts`, and `read-aloud-words.ts`): Markdown without
//! its marks and, by the person's choice, without code; the pieces a voice takes it in; and which word sounds when. How
//! a word is spelled for the word timing model follows T3 Code's apps/server/src/speech/SpeechAligner.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc (Copyright 2026 T3 Tools Inc., MIT).

use std::ops::Range;
use std::sync::LazyLock;

use icu_normalizer::DecomposingNormalizerBorrowed;
use icu_segmenter::WordSegmenter;
use onig::{Captures, Regex};

/// T3 Code's speeds of reading.
pub const SPEEDS: [f64; 4] = [0.75, 1., 1.25, 1.5];
/// What the system's voice takes at once, in characters, as the earlier ADE cut it.
pub const SPEECH_CHUNK: usize = 2048;
/// How much of a text is made into sound at once, and the longest sentence that is not parted.
const PIECE: usize = 300;
const LONGEST_SENTENCE: usize = 1000;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

/// Each mark of a line and what stays of it: its first group, or these words.
static MARKS: LazyLock<Vec<(Regex, Option<&'static str>)>> = LazyLock::new(|| {
    [
        (r"!\[([^\]]*)\]\([^)]*\)", None),
        (r"\[([^\]]+)\]\([^)]*\)", None),
        (r"\[([^\]]+)\]\[[^\]]*\]", None),
        (r"<https?://[^>\s]+>", Some("link")),
        (r"https?://[^\s<>)\]]*[^\s<>)\].,;:!?]", Some("link")),
        (r"</?[a-zA-Z][^>\n]*>", Some("")),
        (r"`([^`\n]+)`", None),
        (r"\*\*(?=\S)([^*\n]+?)(?<=\S)\*\*|\*(?=\S)([^*\n]+?)(?<=\S)\*", None),
        (r"(?<![A-Za-z0-9])(?:__(?=\S)([^_\n]+?)(?<=\S)__|_(?=\S)([^_\n]+?)(?<=\S)_)(?![A-Za-z0-9])", None),
        (r"~~(.+?)~~", None),
    ]
    .into_iter()
    .map(|(pattern, words)| (regex(pattern), words))
    .collect()
});
static LEADS: LazyLock<[Regex; 4]> = LazyLock::new(|| [r"^\s{0,3}(>\s?)+", r"^\s{0,3}#{1,6}\s+", r"\s+#+\s*$", r"^\s*([-*+]|\d+[.)])\s+(\[[ xX]\]\s+)?"].map(regex));
static BREAK: LazyLock<Regex> = LazyLock::new(|| regex(r"\A\s*([-*_]\s*){3,}\z"));
static FENCE: LazyLock<Regex> = LazyLock::new(|| regex(r"\A\s{0,3}(```|~~~)"));
static TABLE_RULE: LazyLock<Regex> = LazyLock::new(|| regex(r"\A\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*\z"));
static BLANKS: LazyLock<Regex> = LazyLock::new(|| regex(r"\n{3,}"));
/// Where a sentence ends, for the system's voice and for a sound made first.
static STOPS: LazyLock<Regex> = LazyLock::new(|| regex(r#"[.!?…]["')\]]*(?=\s)|\n"#));
static ENDS: LazyLock<Regex> = LazyLock::new(|| regex(r#"[.!?…]+["'”’»)\]]*(?=\s)|[。！？]+|\n+"#));

fn spoken_line(line: &str) -> String {
    let mut text = line.to_string();
    for lead in LEADS.iter() {
        text = lead.replace(&text, "");
    }
    if BREAK.is_match(&text) {
        return String::new();
    }
    let cells = text.trim();
    if cells.len() > 1 && cells.starts_with('|') && cells.ends_with('|') {
        text = cells.split('|').map(str::trim).filter(|cell| !cell.is_empty()).collect::<Vec<_>>().join(", ");
    }
    for (mark, words) in MARKS.iter() {
        text = mark.replace_all(&text, |found: &Captures| words.map_or_else(|| found.iter().skip(1).flatten().collect(), str::to_string));
    }
    text.truncate(text.trim_end().len());
    text
}

/// The text of a Markdown reply as a voice should say it.
pub fn speakable_text(markdown: &str, skip_code: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut fence: Option<String> = None;
    for line in markdown.split('\n') {
        let mark = FENCE.captures(line).and_then(|found| found.at(1).map(str::to_string));
        match (&fence, mark) {
            (Some(open), Some(mark)) if *open == mark => fence = None,
            (Some(_), _) if skip_code => {}
            (Some(_), _) => lines.push(line.into()),
            (None, Some(mark)) => fence = Some(mark),
            // A table's rule line, like a thematic break, says nothing.
            (None, None) if TABLE_RULE.is_match(line) => {}
            (None, None) => lines.push(spoken_line(line)),
        }
    }
    BLANKS.replace_all(&lines.join("\n"), "\n\n").trim().to_string()
}

/// A part of the spoken text and where it starts in it, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub text: String,
    pub start: usize,
}

impl Chunk {
    pub fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

/// `text` in pieces of at most `limit` characters, cut after a sentence where one ends in reach, else at a blank, else
/// anywhere.
pub fn speech_chunks(text: &str, limit: usize) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let mut at = 0;
    loop {
        at += text[at..].len() - text[at..].trim_start().len();
        let rest = &text[at..];
        if rest.is_empty() {
            return chunks;
        }
        let end = match rest.char_indices().nth(limit) {
            None => rest.len(),
            Some((most, next)) => {
                // One character past the limit, so a sentence that ends exactly at it still sees its blank.
                let reach = &rest[..most + next.len_utf8()];
                let sentence = STOPS.find_iter(reach).map(|(_, stop)| stop).filter(|stop| *stop <= most).last();
                let blank = || reach.char_indices().rev().find(|(ix, char)| *ix > 0 && char.is_whitespace()).map(|(ix, _)| ix);
                sentence.or_else(blank).unwrap_or(most)
            }
        };
        let piece = rest[..end].trim_end();
        if !piece.is_empty() {
            chunks.push(Chunk { text: piece.into(), start: at });
        }
        at += end;
    }
}

/// `text` in the pieces its sound is made in: whole sentences, for a voice reads one by its end. The first is short, so
/// that reading starts soon. A piece without a letter or a digit has no sound.
pub fn speech_pieces(text: &str) -> Vec<Chunk> {
    let mut pieces: Vec<Chunk> = Vec::new();
    let (mut at, mut last) = (0, 0);
    let cut = |at: &mut usize, end: usize, pieces: &mut Vec<Chunk>| {
        let parts = speech_chunks(&text[*at..end], LONGEST_SENTENCE).into_iter().filter(|part| part.text.contains(char::is_alphanumeric));
        pieces.extend(parts.map(|part| Chunk { start: *at + part.start, ..part }));
        *at = end;
    };
    for end in ENDS.find_iter(text).map(|(_, end)| end).chain([text.len()]) {
        let most = if pieces.is_empty() { 0 } else { PIECE };
        if last > at && text[at..end].chars().count() > most {
            cut(&mut at, last, &mut pieces);
        }
        last = end;
    }
    cut(&mut at, text.len(), &mut pieces);
    pieces
}

/// The word that starts at `offset`, up to the next blank.
pub fn word_length(text: &str, offset: usize) -> usize {
    text.get(offset..).map_or(0, |rest| rest.find(char::is_whitespace).unwrap_or(rest.len()))
}

/// The words of `text` by Unicode's rules, with those of languages that write none apart.
pub fn words(text: &str) -> Vec<Range<usize>> {
    static SEGMENTER: LazyLock<icu_segmenter::WordSegmenterBorrowed<'static>> = LazyLock::new(|| WordSegmenter::new_auto(Default::default()));
    let mut from = 0;
    let mut found = Vec::new();
    for (end, kind) in SEGMENTER.segment_str(text).iter_with_word_type() {
        if kind.is_word_like() {
            found.push(from..end);
        }
        from = end;
    }
    found
}

/// A word of a sound; `start` is where it would be as a part of the whole.
#[derive(Clone, Debug, PartialEq)]
pub struct SpokenWord {
    pub range: Range<usize>,
    pub start: f64,
}

/// The words of `text`, and where each starts as a part of the whole sound: a voice takes longer over a longer word and
/// rests after a comma or a sentence.
pub fn spoken_words(text: &str) -> Vec<SpokenWord> {
    let rest = |between: &str| -> f64 {
        let of = |char: char| match char {
            '.' | '!' | '?' | '…' | '。' | '！' | '？' | '\n' => 6.,
            ',' | ';' | ':' | '，' | '；' | '：' | '—' | '–' => 3.,
            _ => 0.,
        };
        between.chars().map(of).sum()
    };
    let (mut words, mut weight, mut after) = (Vec::new(), 0., 0);
    for range in self::words(text) {
        weight += rest(&text[after..range.start]);
        after = range.end;
        words.push(SpokenWord { range: range.clone(), start: weight });
        weight += text[range].chars().count() as f64 + 1.;
    }
    // What rests after the last word is not part of the sound.
    let whole = f64::max(weight, 1.);
    for word in &mut words {
        word.start /= whole;
    }
    words
}

/// `word` in the model's alphabet, ASCII letters in lower case and apostrophes; None for one it cannot find: a number, or
/// a word with a letter outside the Latin alphabet.
pub fn spelling(word: &str) -> Option<String> {
    let mut spelled = String::new();
    for letter in DecomposingNormalizerBorrowed::new_nfkd().normalize(&word.to_lowercase()).chars() {
        match letter {
            'a'..='z' | '\'' => spelled.push(letter),
            'ß' => spelled.push_str("ss"),
            'æ' => spelled.push_str("ae"),
            'œ' => spelled.push_str("oe"),
            'ø' => spelled.push('o'),
            'đ' | 'ð' => spelled.push('d'),
            'þ' => spelled.push_str("th"),
            'ł' => spelled.push('l'),
            'ı' => spelled.push('i'),
            'ŋ' => spelled.push_str("ng"),
            'ħ' => spelled.push('h'),
            // A mark over a letter counts as alphabetic in some scripts, and only a letter tells the alphabet.
            _ if letter.is_alphabetic() => return None,
            _ => {}
        }
    }
    spelled.contains(|letter: char| letter.is_ascii_lowercase()).then_some(spelled)
}

/// When each of `words` starts in a sound of `duration` seconds: at the time found for it, or spread between the nearest
/// ones that have a time.
pub fn word_starts(words: &[SpokenWord], duration: f64, times: Option<&[Option<(f64, f64)>]>) -> Vec<f64> {
    let part = |ix: usize| words.get(ix).map_or(1., |word| word.start);
    let mut starts = Vec::with_capacity(words.len());
    // When the word before the first one without a start ended.
    let mut after = 0.;
    let spread = |starts: &mut Vec<f64>, end: usize, after: f64, until: f64| {
        let from = part(starts.len());
        let whole = Some(part(end) - from).filter(|whole| *whole != 0.).unwrap_or(1.);
        for ix in starts.len()..end {
            starts.push(after + (part(ix) - from) / whole * f64::max(until - after, 0.));
        }
    };
    for (ix, time) in times.unwrap_or_default().iter().take(words.len()).enumerate() {
        if let Some((start, end)) = time {
            spread(&mut starts, ix, after, *start);
            starts.push(*start);
            after = *end;
        }
    }
    spread(&mut starts, words.len(), after, duration);
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_blocks_are_skipped_and_marks_are_not_spoken() {
        let markdown = [
            "## Plan for `main.rs`",
            "",
            "1. **Fix** the _parser_ and ~~ignore~~ the rest.",
            "- See [the docs](https://example.test/docs) and ![a diagram](d.png).",
            "> quoted line",
            "",
            "```rust",
            "fn main() {}",
            "```",
            "",
            "Keep snake_case_names and 2 * 3 as they are. <b>Done</b>",
        ];
        let spoken = ["Plan for main.rs", "", "Fix the parser and ignore the rest.", "See the docs and a diagram.", "quoted line", "", "Keep snake_case_names and 2 * 3 as they are. Done"];
        assert_eq!(speakable_text(&markdown.join("\n"), true), spoken.join("\n"));
    }

    #[test]
    fn code_is_read_when_asked_for_without_its_fences() {
        assert_eq!(speakable_text("Run:\n\n```sh\ncargo test\n```\n", false), "Run:\n\ncargo test");
        assert_eq!(speakable_text("~~~\nplain\n~~~", false), "plain");
        assert_eq!(speakable_text("```ts\nconst a = 1;\n```", true), "");
        assert_eq!(speakable_text("   \n\n", true), "");
        // An unclosed fence hides the rest, as it is drawn as code.
        assert_eq!(speakable_text("Before\n```\nconst a = 1;", true), "Before");
    }

    #[test]
    fn tables_are_read_by_the_cell_and_bare_links_are_named() {
        assert_eq!(speakable_text("| Name | State |\n|---|:--:|\n| a | ok |", true), "Name, State\na, ok");
        assert_eq!(speakable_text("Open https://example.test/a/b?c=1 or <https://example.test>.", true), "Open link or link.");
    }

    fn cut(text: &str, limit: usize) -> Vec<String> {
        let chunks = speech_chunks(text, limit);
        for chunk in &chunks {
            assert!((1..=limit).contains(&chunk.text.chars().count()));
            assert_eq!(&text[chunk.start..chunk.end()], chunk.text);
        }
        chunks.into_iter().map(|chunk| chunk.text).collect()
    }

    #[test]
    fn a_long_text_is_cut_at_a_sentence_a_blank_or_anywhere() {
        assert_eq!(cut("Hello there.", 2048), ["Hello there."]);
        assert!(cut("  \n ", 2048).is_empty());
        assert_eq!(cut("One two three. Four five six! Seven eight? Nine.", 20), ["One two three.", "Four five six!", "Seven eight? Nine."]);
        assert_eq!(cut("alpha beta gamma delta epsilon", 12), ["alpha beta", "gamma delta", "epsilon"]);
        assert_eq!(cut("abcdefghijklmnop", 6), ["abcdef", "ghijkl", "mnop"]);
        assert_eq!(cut(&format!("{}.", "word ".repeat(1000).trim()), SPEECH_CHUNK).len(), 3);
    }

    #[test]
    fn a_sound_is_made_of_whole_sentences_the_first_alone() {
        let text = format!("Short one. {}\n\n***\n\nLast.", "A sentence of a few words. ".repeat(20));
        let pieces = speech_pieces(&text);
        assert_eq!(pieces[0].text, "Short one.");
        assert!(pieces.len() > 2 && pieces.iter().all(|piece| piece.text.contains(char::is_alphanumeric) && piece.text.chars().count() <= PIECE + 30));
        for piece in &pieces {
            assert_eq!(&text[piece.start..piece.end()], piece.text);
        }
    }

    #[test]
    fn words_are_placed_by_their_length_and_the_rests_between_them() {
        let words = spoken_words("One, extraordinary two.");
        assert_eq!(words.iter().map(|word| word.range.start).collect::<Vec<_>>(), [0, 5, 19]);
        assert_eq!(words[0].start, 0.);
        assert!(words[2].start - words[1].start > words[1].start - words[0].start && words[2].start < 1.);
        assert!(spoken_words("").is_empty());
    }

    #[test]
    fn words_are_spelled_in_plain_letters() {
        for (word, said) in [("Café", "cafe"), ("Straße", "strasse"), ("don't", "don't"), ("Łódź", "lodz"), ("read.ts", "readts")] {
            assert_eq!(spelling(word).as_deref(), Some(said));
        }
        for word in ["25", "'", "設定", "привет", "مرحبا", "α1"] {
            assert_eq!(spelling(word), None, "{word}");
        }
    }

    #[test]
    fn words_start_where_they_were_found_and_the_others_between_them() {
        let text = "Alpha beta 25 gamma 設定 終わり";
        let words = spoken_words(text);
        let time = |word: &str| match word {
            "Alpha" => Some((0.3, 0.6)),
            "beta" => Some((0.7, 1.)),
            "gamma" => Some((1.6, 2.)),
            _ => None,
        };
        let times: Vec<_> = words.iter().map(|word| time(&text[word.range.clone()])).collect();
        let starts = word_starts(&words, 4., Some(&times));
        assert_eq!(starts[..5], [0.3, 0.7, 1., 1.6, 2.]);
        assert!(starts.is_sorted() && starts.last().is_some_and(|last| *last < 4.));
        let none = vec![None; words.len()];
        assert_eq!(word_starts(&words, 4., Some(&none)), word_starts(&words, 4., None));
        assert!(word_starts(&words, 4., None).iter().zip(&words).all(|(start, word)| (start - word.start * 4.).abs() < 1e-6));
        assert!(word_starts(&[], 4., None).is_empty());
    }

    #[test]
    fn words_before_the_first_one_found_have_the_time_up_to_it() {
        let words = spoken_words("設定 delta");
        let last = words.len() - 1;
        let times: Vec<_> = (0..words.len()).map(|ix| (ix == last).then_some((0.9, 1.3))).collect();
        let starts = word_starts(&words, 2., Some(&times));
        assert_eq!((starts[0], starts[last]), (0., 0.9));
        assert!(starts[..last].iter().all(|start| *start < 0.9));
    }
}
