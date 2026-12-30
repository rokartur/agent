//! Agent's addition: where a line may end, as Blink has it. Upstream breaks by Unicode's rules alone, so a path ended a
//! line after any of its slashes; here it moves to the next line whole and is cut only where it does not fit that.

use icu_segmenter::LineSegmenter;

/// Blink's own pairs of ASCII signs: `last` and `next` stand side by side, `before` in front of them.
fn ascii(before: Option<char>, last: char, next: char) -> bool {
    match (last, next) {
        // A minus and its number stay together, `ABCD-1234` does not.
        ('-', '0'..='9') => before.is_some_and(|before| before.is_ascii_alphanumeric()),
        ('$' | '\'' | '(' | '/' | '0'..='9' | '<' | '@' | 'A'..='Z' | '[' | '^'..='`' | 'a'..='z' | '{', _) => false,
        (_, '!' | ')' | ',' | '.' | '/' | ':' | ';' | '?' | ']' | '}') | ('-', '$') | ('?', '"' | '\'') => false,
        (_, '(' | '<' | '[' | '{') | ('-' | '?', _) => true,
        _ => false,
    }
}

/// The places after which a line of `text` may end, the text's own end last.
pub fn line_breaks(text: &str) -> Vec<usize> {
    let mut places = Vec::new();
    let mut unicode = None;
    let (mut before, mut last) = (None, None);
    for (at, next) in text.char_indices() {
        let blank = |char: char| matches!(char, ' ' | '\t' | '\n');
        let breaks = match last {
            None => false,
            Some(_) if blank(next) => false,
            Some(last) if blank(last) => true,
            Some(last) if last.is_ascii() && next.is_ascii() => ascii(before, last, next),
            Some(last) if last == '’' && next.is_ascii() || last.is_ascii() && next == '’' => false,
            Some(_) => {
                let known = unicode.get_or_insert_with(|| {
                    LineSegmenter::new_for_non_complex_scripts(Default::default())
                        .segment_str(text)
                        .collect::<Vec<_>>()
                });
                known.binary_search(&at).is_ok()
            }
        };
        if breaks {
            places.push(at);
        }
        (before, last) = (last, Some(next));
    }
    places.push(text.len());
    places
}

#[cfg(test)]
mod tests {
    use super::line_breaks;

    fn words(text: &str) -> Vec<&str> {
        let mut start = 0;
        line_breaks(text)
            .into_iter()
            .map(|end| &text[std::mem::replace(&mut start, end)..end])
            .collect()
    }

    #[test]
    fn text_breaks_where_blink_breaks_it() {
        assert_eq!(words("src/ui/kit.rs:120 is  a-b"), ["src/ui/kit.rs:120 ", "is  ", "a-", "b"]);
        assert_eq!(
            words("a -1 AB-12 x?y=1 f(x)[0]"),
            ["a ", "-1 ", "AB-", "12 ", "x?", "y=1 ", "f(x)", "[0]"]
        );
        assert_eq!(words("it’s 漢字"), ["it’s ", "漢", "字"]);
        assert_eq!(words(""), [""]);
        // What Chromium answered for text that is not all ASCII.
        for text in ["‘a", "a·b", "é/b", "é(b", "a\u{a0}b", "“a”b", "a“b", "中/a", "×b", "a€5", "5€b", "a°b"] {
            assert_eq!(words(text), [text]);
        }
        for (text, parts) in [
            ("a…b", ["a…", "b"]),
            ("a–b", ["a–", "b"]),
            ("a/é", ["a/", "é"]),
            ("a-é", ["a-", "é"]),
            ("a?é", ["a?", "é"]),
            ("a中", ["a", "中"]),
            ("a)中", ["a)", "中"]),
        ] {
            assert_eq!(words(text), parts);
        }
        assert_eq!(words("a—b"), ["a", "—", "b"]);
    }
}
