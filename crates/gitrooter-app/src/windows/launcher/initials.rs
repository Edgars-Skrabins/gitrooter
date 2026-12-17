const MAX_INITIALS: usize = 2;

pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '.')
        .filter(|word| !word.is_empty())
        .collect();
    let letters: String = if words.len() >= MAX_INITIALS {
        words
            .iter()
            .filter_map(|word| word.chars().next())
            .take(MAX_INITIALS)
            .collect()
    } else {
        words
            .first()
            .map(|word| word.chars().take(MAX_INITIALS).collect())
            .unwrap_or_default()
    };
    letters.to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_words_use_their_first_letters() {
        assert_eq!(initials("octocat"), "OC");
        assert_eq!(initials("x"), "X");
    }

    #[test]
    fn several_words_use_each_first_letter() {
        assert_eq!(initials("Mona Lisa Octocat"), "ML");
        assert_eq!(initials("hello-world"), "HW");
        assert_eq!(initials("  spaced   out "), "SO");
    }

    #[test]
    fn empty_names_have_no_initials() {
        assert_eq!(initials(""), "");
        assert_eq!(initials(" - "), "");
    }
}
