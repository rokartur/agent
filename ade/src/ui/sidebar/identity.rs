//! A project's letters and their color, made from its name (T3 Code's `projectMonogram.ts` and `projectIdentity.ts`).

/// The names of T3 Code's project colors in its order; a name's hash picks one.
pub const COLORS: [&str; 18] =
    ["gray", "red", "orange", "amber", "yellow", "lime", "green", "emerald", "teal", "cyan", "sky", "blue", "indigo", "violet", "purple", "fuchsia", "pink", "rose"];

/// Han, Hiragana, Katakana and Hangul: one glyph says enough.
fn single(letter: char) -> bool {
    matches!(letter, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{2fdf}' | '\u{3005}'..='\u{3007}' | '\u{3021}'..='\u{30ff}' | '\u{3130}'..='\u{318f}' | '\u{31f0}'..='\u{31ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

fn upper(letter: char) -> char {
    letter.to_uppercase().next().unwrap_or(letter)
}

/// Two initials, a digit of the first word in place of the second when it has one, or one glyph of a script that has no
/// initials.
pub fn monogram(name: &str) -> String {
    let words: Vec<&str> = name.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let Some(first) = words.first() else { return "PR".into() };
    let mut letters = first.chars();
    let initial = letters.next().unwrap_or_default();
    if single(initial) {
        return initial.into();
    }
    let last = if words.len() > 1 { words[words.len() - 1].chars().next() } else { first.chars().next_back() };
    let second = letters.find(|letter| letter.is_numeric()).or(last).unwrap_or(initial);
    [upper(initial), upper(second)].iter().collect()
}

/// The place of a project's color in [`COLORS`].
pub fn color(name: &str) -> usize {
    let name = name.trim().to_lowercase();
    let seed = if name.is_empty() { "project" } else { &name };
    seed.chars().fold(0, |index, letter| (index * 31 + letter as usize) % COLORS.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monogram_is_two_initials_a_digit_or_one_glyph() {
        assert_eq!(["colours-demo", "agent", "t3code", "東京", "", "żółty dom"].map(monogram), ["CD", "AT", "T3", "東", "PR", "ŻD"]);
    }

    #[test]
    fn the_color_follows_t3s_hash_of_the_name() {
        assert_eq!(["colours-demo", "Colours-Demo ", "repo", "agent"].map(|name| COLORS[color(name)]), ["blue", "blue", "indigo", "rose"]);
        assert_eq!(color(""), color("project"));
    }
}
