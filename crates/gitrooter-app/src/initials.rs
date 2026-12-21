pub fn initials(name: &str, fallback: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.'))
        .filter(|word| !word.is_empty())
        .collect();
    let letters: String = match words.as_slice() {
        [] => fallback.chars().take(1).collect(),
        [only] => only.chars().take(1).collect(),
        [first, .., last] => first.chars().take(1).chain(last.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_come_from_the_first_and_last_words() {
        assert_eq!(initials("Ada Lovelace", "a@x"), "AL");
        assert_eq!(initials("grace brewster murray hopper", "g@x"), "GH");
        assert_eq!(initials("hello-world", ""), "HW");
        assert_eq!(initials("linus", "l@x"), "L");
        assert_eq!(initials("  ", "zed@x"), "Z");
        assert_eq!(initials("", ""), "");
    }
}
