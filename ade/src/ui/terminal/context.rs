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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_quoted_line_by_line_after_which_lines_it_is() {
        let quoted = quote(&Selected { text: "/help\n\n<script>sample</script>".into(), first: 23, last: 25 });
        assert_eq!(quoted, "> Terminal output (lines 23–25):\n> /help\n>\n> <script>sample</script>");
        let one = quote(&Selected { text: "example".into(), first: 3, last: 3 });
        assert_eq!(one, "> Terminal output (line 3):\n> example");
    }
}
