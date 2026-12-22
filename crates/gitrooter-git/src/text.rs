pub(crate) const BINARY_PROBE_BYTES: usize = 8_000;

pub(crate) fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub(crate) fn is_binary(content: &[u8]) -> bool {
    content
        .iter()
        .take(BINARY_PROBE_BYTES)
        .any(|byte| *byte == 0)
}

pub(crate) fn unquote(text: &[u8]) -> String {
    if text.len() < 2 || text[0] != b'"' || text[text.len() - 1] != b'"' {
        return lossy(text);
    }
    let inner = &text[1..text.len() - 1];
    let mut bytes = Vec::with_capacity(inner.len());
    let mut index = 0;
    while index < inner.len() {
        let byte = inner[index];
        index += 1;
        if byte != b'\\' || index >= inner.len() {
            bytes.push(byte);
            continue;
        }
        let escaped = inner[index];
        index += 1;
        match escaped {
            b'a' => bytes.push(0x07),
            b'b' => bytes.push(0x08),
            b'f' => bytes.push(0x0c),
            b'n' => bytes.push(b'\n'),
            b'r' => bytes.push(b'\r'),
            b't' => bytes.push(b'\t'),
            b'v' => bytes.push(0x0b),
            b'0'..=b'7' => {
                let mut value = u32::from(escaped - b'0');
                let mut digits = 1;
                while digits < 3 && index < inner.len() && (b'0'..=b'7').contains(&inner[index]) {
                    value = value * 8 + u32::from(inner[index] - b'0');
                    index += 1;
                    digits += 1;
                }
                bytes.push(value as u8);
            }
            other => bytes.push(other),
        }
    }
    lossy(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_plain_text_alone() {
        assert_eq!(unquote(b"a/b c.txt"), "a/b c.txt");
    }

    #[test]
    fn unquotes_escapes() {
        assert_eq!(unquote(br#""a\tb\"c\\d""#), "a\tb\"c\\d");
    }

    #[test]
    fn unquotes_octal_utf8() {
        assert_eq!(unquote(br#""caf\303\251""#), "café");
    }
}
