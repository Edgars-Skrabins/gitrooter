use slint::{ModelRc, StyledText, VecModel};

use crate::{MarkdownBlock, MarkdownBlockKind, MarkdownRow};

const FENCES: [&str; 2] = ["```", "~~~"];
const EMOJI: [(&str, &str); 56] = [
    ("100", "💯"),
    ("+1", "👍"),
    ("-1", "👎"),
    ("thumbsup", "👍"),
    ("thumbsdown", "👎"),
    ("tada", "🎉"),
    ("rocket", "🚀"),
    ("sparkles", "✨"),
    ("bug", "🐛"),
    ("fire", "🔥"),
    ("heart", "❤️"),
    ("eyes", "👀"),
    ("white_check_mark", "✅"),
    ("heavy_check_mark", "✔️"),
    ("x", "❌"),
    ("warning", "⚠️"),
    ("construction", "🚧"),
    ("memo", "📝"),
    ("books", "📚"),
    ("book", "📖"),
    ("lock", "🔒"),
    ("key", "🔑"),
    ("zap", "⚡"),
    ("recycle", "♻️"),
    ("wrench", "🔧"),
    ("hammer", "🔨"),
    ("gear", "⚙️"),
    ("package", "📦"),
    ("arrow_up", "⬆️"),
    ("arrow_down", "⬇️"),
    ("arrow_right", "➡️"),
    ("arrow_left", "⬅️"),
    ("red_circle", "🔴"),
    ("green_circle", "🟢"),
    ("yellow_circle", "🟡"),
    ("large_blue_circle", "🔵"),
    ("question", "❓"),
    ("exclamation", "❗"),
    ("bulb", "💡"),
    ("mag", "🔍"),
    ("robot", "🤖"),
    ("art", "🎨"),
    ("lipstick", "💄"),
    ("ambulance", "🚑"),
    ("boom", "💥"),
    ("pray", "🙏"),
    ("clap", "👏"),
    ("smile", "😄"),
    ("thinking", "🤔"),
    ("pushpin", "📌"),
    ("link", "🔗"),
    ("calendar", "📆"),
    ("chart_with_upwards_trend", "📈"),
    ("information_source", "ℹ️"),
    ("no_entry", "⛔"),
    ("star", "⭐"),
];
const DROPPED_TAGS: [&str; 41] = [
    "a",
    "b",
    "blockquote",
    "br",
    "center",
    "code",
    "del",
    "details",
    "div",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "ol",
    "p",
    "picture",
    "pre",
    "s",
    "small",
    "source",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
    "video",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Block {
    Text(String),
    Heading(String),
    Code(String),
    Table(Vec<Vec<String>>),
}

pub fn markdown_blocks(markdown: &str) -> ModelRc<MarkdownBlock> {
    let blocks: Vec<MarkdownBlock> = split(markdown).into_iter().map(view).collect();
    ModelRc::new(VecModel::from(blocks))
}

pub fn is_web_address(address: &str) -> bool {
    ["https://", "http://"]
        .iter()
        .any(|scheme| address.starts_with(scheme))
}

fn view(block: Block) -> MarkdownBlock {
    let empty = MarkdownBlock::default();
    match block {
        Block::Text(text) => MarkdownBlock {
            kind: MarkdownBlockKind::Text,
            text: styled(&text),
            ..empty
        },
        Block::Heading(text) => MarkdownBlock {
            kind: MarkdownBlockKind::Heading,
            text: styled(&text),
            ..empty
        },
        Block::Code(code) => MarkdownBlock {
            kind: MarkdownBlockKind::Code,
            code: code.into(),
            ..empty
        },
        Block::Table(rows) => {
            let rows: Vec<MarkdownRow> = rows
                .iter()
                .map(|cells| {
                    let cells: Vec<StyledText> = cells.iter().map(|cell| styled(cell)).collect();
                    MarkdownRow {
                        cells: ModelRc::new(VecModel::from(cells)),
                    }
                })
                .collect();
            MarkdownBlock {
                kind: MarkdownBlockKind::Table,
                rows: ModelRc::new(VecModel::from(rows)),
                ..empty
            }
        }
    }
}

fn styled(text: &str) -> StyledText {
    StyledText::from_markdown(&supported(text))
        .unwrap_or_else(|_| StyledText::from_plain_text(text))
}

fn split(markdown: &str) -> Vec<Block> {
    let markdown = without_comments(&markdown.replace("\r\n", "\n"));
    let mut blocks = Vec::new();
    let mut text = String::new();
    let mut lines = markdown.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(fence) = FENCES.iter().find(|fence| trimmed.starts_with(**fence)) {
            finish(&mut text, &mut blocks);
            let code: Vec<&str> = lines
                .by_ref()
                .take_while(|line| !line.trim().starts_with(fence))
                .collect();
            blocks.push(Block::Code(code.join("\n")));
        } else if trimmed.contains('|') && lines.peek().is_some_and(|next| is_table_rule(next)) {
            finish(&mut text, &mut blocks);
            lines.next();
            let mut rows = vec![table_cells(trimmed)];
            while let Some(row) = lines.next_if(|line| line.contains('|')) {
                rows.push(table_cells(row));
            }
            let columns = rows[0].len();
            for row in &mut rows {
                row.resize(columns, String::new());
            }
            blocks.push(Block::Table(rows));
        } else if let Some(heading) = heading(trimmed) {
            finish(&mut text, &mut blocks);
            blocks.push(Block::Heading(heading.to_owned()));
        } else if trimmed.is_empty() {
            finish(&mut text, &mut blocks);
        } else if !is_rule(trimmed) {
            text.push_str(line);
            text.push('\n');
        }
    }
    finish(&mut text, &mut blocks);
    blocks
}

fn finish(text: &mut String, blocks: &mut Vec<Block>) {
    let finished = std::mem::take(text);
    if !finished.trim().is_empty() {
        blocks.push(Block::Text(finished.trim_end().to_owned()));
    }
}

fn heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    let level = line.len() - rest.len();
    (1..=6)
        .contains(&level)
        .then(|| rest.strip_prefix(' '))
        .flatten()
        .map(|text| text.trim_end_matches('#').trim())
        .filter(|text| !text.is_empty())
}

fn is_table_rule(line: &str) -> bool {
    let line = line.trim();
    line.contains('-')
        && line.contains('|')
        && line
            .chars()
            .all(|character| matches!(character, '|' | '-' | ':' | ' '))
}

fn table_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.replace("\\|", "\u{0}")
        .split('|')
        .map(|cell| cell.trim().replace('\u{0}', "|"))
        .collect()
}

fn is_rule(line: &str) -> bool {
    line.len() >= 3
        && ['-', '*', '_', '=']
            .iter()
            .any(|mark| line.chars().all(|character| character == *mark))
}

fn without_comments(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        kept.push_str(&rest[..start]);
        rest = rest[start..]
            .find("-->")
            .map_or("", |end| &rest[start + end + 3..]);
    }
    kept.push_str(rest);
    kept
}

fn supported(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            let line = without_quote(line)
                .replacen("- [ ] ", "- ⬜ ", 1)
                .replacen("- [x] ", "- ✅ ", 1)
                .replacen("- [X] ", "- ✅ ", 1);
            outside_code(&line, |part| {
                with_emoji(&without_tags(&with_image_links(part)))
            })
        })
        .collect();
    lines.join("\n")
}

fn without_quote(line: &str) -> &str {
    let mut line = line;
    while let Some(rest) = line.trim_start().strip_prefix('>') {
        line = rest.strip_prefix(' ').unwrap_or(rest);
    }
    line
}

fn outside_code(line: &str, change: impl Fn(&str) -> String) -> String {
    let parts: Vec<String> = line
        .split('`')
        .enumerate()
        .map(|(index, part)| {
            if index % 2 == 0 {
                change(part)
            } else {
                part.to_owned()
            }
        })
        .collect();
    parts.join("`")
}

fn with_image_links(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        kept.push_str(&rest[..start]);
        let image = &rest[start + 2..];
        let Some(end) = image.find(']') else {
            break;
        };
        kept.push_str(&format!("[{}]", image_label(&image[..end])));
        rest = &image[end + 1..];
    }
    kept.push_str(rest);
    kept
}

fn image_label(description: &str) -> String {
    if description.is_empty() {
        "Image".to_owned()
    } else {
        format!("Image: {description}")
    }
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let length = tag[start..].find('"')?;
    Some(&tag[start..start + length])
}

fn with_emoji(text: &str) -> String {
    let mut text = text.to_owned();
    for (code, emoji) in EMOJI {
        if text.contains(':') {
            text = text.replace(&format!(":{code}:"), emoji);
        }
    }
    text
}

fn without_tags(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        kept.push_str(&rest[..start]);
        let tag = &rest[start + 1..];
        match tag.find('>') {
            Some(end) if is_web_address(tag) => {
                let address = &tag[..end];
                kept.push_str(&format!("[{address}]({address})"));
                rest = &tag[end + 1..];
            }
            Some(end) if is_dropped(&tag[..end]) => {
                if tag.starts_with("img ")
                    && let Some(address) = attribute(&tag[..end], "src")
                {
                    let label = image_label(attribute(&tag[..end], "alt").unwrap_or_default());
                    kept.push_str(&format!("[{label}]({address})"));
                }
                rest = &tag[end + 1..];
            }
            _ => {
                kept.push_str("\\<");
                rest = tag;
            }
        }
    }
    kept.push_str(rest);
    kept
}

fn is_dropped(tag: &str) -> bool {
    let name: String = tag
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    DROPPED_TAGS.contains(&name.to_ascii_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_headings_and_code_become_blocks() {
        let markdown = "## What ##\r\nOne\ntwo\n\n---\n<!-- hidden\ntext -->\n```rust\n# not a heading\n\nlet a = 1;\n```\nEnd #5";
        assert_eq!(
            split(markdown),
            [
                Block::Heading("What".to_owned()),
                Block::Text("One\ntwo".to_owned()),
                Block::Code("# not a heading\n\nlet a = 1;".to_owned()),
                Block::Text("End #5".to_owned()),
            ]
        );
        assert_eq!(split("<!-- never closed"), []);
        assert_eq!(split("```\nopen"), [Block::Code("open".to_owned())]);
    }

    #[test]
    fn unsupported_markdown_is_rewritten() {
        let cases = [
            ("> quoted", "quoted"),
            ("- [x] done", "- ✅ done"),
            ("![shot](https://a/b.png)", "[Image: shot](https://a/b.png)"),
            ("![](https://a/b.png)", "[Image](https://a/b.png)"),
            (
                "<img width=\"9\" src=\"https://a/b.png\">",
                "[Image](https://a/b.png)",
            ),
            (":tada: `:tada:` 10:30:00", "🎉 `:tada:` 10:30:00"),
            ("<details>More</details>", "More"),
            ("<sub>Small</sub>", "Small"),
            ("Vec<String> and `Vec<u8>`", "Vec\\<String> and `Vec<u8>`"),
            ("<https://a.b>", "[https://a.b](https://a.b)"),
        ];
        for (markdown, expected) in cases {
            assert_eq!(supported(markdown), expected);
            assert!(StyledText::from_markdown(&supported(markdown)).is_ok());
        }
    }

    #[test]
    fn tables_become_rows_of_the_same_length() {
        let markdown = "Before\n| A | B |\n|---|:-:|\n| 1 | x \\| y |\n| 2 |\nAfter";
        let row = |cells: &[&str]| cells.iter().map(|cell| (*cell).to_owned()).collect();
        assert_eq!(
            split(markdown),
            [
                Block::Text("Before".to_owned()),
                Block::Table(vec![
                    row(&["A", "B"]),
                    row(&["1", "x | y"]),
                    row(&["2", ""])
                ]),
                Block::Text("After".to_owned()),
            ]
        );
        assert_eq!(split("a | b"), [Block::Text("a | b".to_owned())]);
    }

    #[test]
    fn only_web_addresses_can_be_opened() {
        assert!(is_web_address("https://github.com"));
        assert!(!is_web_address("file:///etc/passwd"));
        assert!(!is_web_address("calc.exe"));
    }
}
