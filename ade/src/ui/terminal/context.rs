//! A terminal's output as the quote of a message (`terminal-context.tsx`).

/// Selected output with its first and last line, counted from the top of the scrollback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub text: String,
    pub first: usize,
    pub last: usize,
}

/// The output as a block quote that says where it is from. Every line is quoted, blank ones and those that begin with a
/// slash command included, and the text stays with the draft when the terminal is gone.
pub fn quote(Selected { text, first, last }: &Selected) -> String {
    let range = if first == last { format!("line {first}") } else { format!("lines {first}–{last}") };
    let lines = format!("Terminal output ({range}):\n{text}");
    lines.split('\n').map(|line| if line.is_empty() { ">".into() } else { format!("> {line}") }).collect::<Vec<String>>().join("\n")
}

/// What the chip of a quote says, `Terminal output (lines 23–25)`; None for a quote that is not a terminal's.
pub fn label(quote: &str) -> Option<&str> {
    let (label, _) = quote.strip_prefix("> ")?.split_once(":\n")?;
    let range = label.strip_prefix("Terminal output (line")?.strip_suffix(')')?;
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let known = match range.strip_prefix("s ").unwrap_or(range.trim_start()).split_once('–') {
        Some((first, last)) => number(first) && number(last),
        None => number(range.strip_prefix("s ").unwrap_or(range.trim_start())),
    };
    known.then_some(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_quoted_line_by_line_and_its_chip_says_which_lines() {
        let quoted = quote(&Selected { text: "/help\n\n<script>sample</script>".into(), first: 23, last: 25 });
        assert_eq!(quoted, "> Terminal output (lines 23–25):\n> /help\n>\n> <script>sample</script>");
        assert_eq!(label(&quoted), Some("Terminal output (lines 23–25)"));
        let one = quote(&Selected { text: "example".into(), first: 3, last: 3 });
        assert_eq!(one, "> Terminal output (line 3):\n> example");
        assert_eq!(label(&one), Some("Terminal output (line 3)"));
        assert_eq!((label("> Terminal output (lines x):\n> a"), label("> Something else:\n> a")), (None, None));
    }
}
