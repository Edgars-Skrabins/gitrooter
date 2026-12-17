use std::ops::Range;

use gitrooter_git::{DiffLineKind, Hunk};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use crate::diff_view::line_limit::is_long_line;

const SCOPE_RULES: &[(&str, TokenKind)] = &[
    ("punctuation.definition.comment", TokenKind::Comment),
    ("punctuation.definition.string", TokenKind::String),
    ("comment", TokenKind::Comment),
    ("string", TokenKind::String),
    ("constant.character.escape", TokenKind::String),
    ("constant.numeric", TokenKind::Number),
    ("constant", TokenKind::Constant),
    ("entity.name.function", TokenKind::Function),
    ("support.function", TokenKind::Function),
    ("variable.function", TokenKind::Function),
    ("entity.name.tag", TokenKind::Tag),
    ("entity.other.attribute-name", TokenKind::Attribute),
    ("entity.other.inherited-class", TokenKind::Type),
    ("entity.name", TokenKind::Type),
    ("support.type", TokenKind::Type),
    ("support.class", TokenKind::Type),
    ("keyword.operator", TokenKind::Operator),
    ("keyword", TokenKind::Keyword),
    ("storage", TokenKind::Keyword),
    ("variable.language", TokenKind::Keyword),
    ("variable", TokenKind::Variable),
    ("punctuation", TokenKind::Punctuation),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
    Constant,
    Type,
    Function,
    Variable,
    Operator,
    Punctuation,
    Tag,
    Attribute,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

pub struct Highlighter {
    syntaxes: SyntaxSet,
    rules: Vec<(Scope, TokenKind)>,
}

impl Default for Highlighter {
    fn default() -> Highlighter {
        Highlighter::new()
    }
}

impl Highlighter {
    pub fn new() -> Highlighter {
        Highlighter {
            syntaxes: SyntaxSet::load_defaults_newlines(),
            rules: SCOPE_RULES
                .iter()
                .filter_map(|(scope, kind)| Scope::new(scope).ok().map(|scope| (scope, *kind)))
                .collect(),
        }
    }

    pub fn syntax_name(&self, path: &str) -> &str {
        &self.syntax_for(path, None).name
    }

    pub fn highlight_lines(&self, path: &str, lines: &[&str]) -> Vec<Vec<HighlightSpan>> {
        let syntax = self.syntax_for(path, lines.first().copied());
        self.highlight_sequence(syntax, lines.iter().copied())
    }

    pub fn highlight_hunk(&self, path: &str, hunk: &Hunk) -> Vec<Vec<HighlightSpan>> {
        let starts_file = hunk.old_start <= 1 || hunk.new_start <= 1;
        let first_line = hunk
            .lines
            .iter()
            .find(|line| line.kind != DiffLineKind::NoNewline)
            .filter(|_| starts_file)
            .map(|line| line.text.as_str());
        let syntax = self.syntax_for(path, first_line);
        let mut spans = vec![Vec::new(); hunk.lines.len()];
        for side in [DiffLineKind::Removed, DiffLineKind::Added] {
            let indices: Vec<usize> = hunk
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| line.kind == side || line.kind == DiffLineKind::Context)
                .map(|(index, _)| index)
                .collect();
            let texts = indices.iter().map(|index| hunk.lines[*index].text.as_str());
            for (index, line_spans) in indices.iter().zip(self.highlight_sequence(syntax, texts)) {
                if side == DiffLineKind::Added || hunk.lines[*index].kind == side {
                    spans[*index] = line_spans;
                }
            }
        }
        spans
    }

    fn syntax_for(&self, path: &str, first_line: Option<&str>) -> &SyntaxReference {
        let name = path.rsplit('/').next().unwrap_or(path);
        let extension = name.rsplit_once('.').map(|(_, extension)| extension);
        self.syntaxes
            .find_syntax_by_extension(name)
            .or_else(|| {
                extension.and_then(|extension| self.syntaxes.find_syntax_by_extension(extension))
            })
            .or_else(|| first_line.and_then(|line| self.syntaxes.find_syntax_by_first_line(line)))
            .unwrap_or_else(|| self.syntaxes.find_syntax_plain_text())
    }

    fn highlight_sequence<'a>(
        &self,
        syntax: &SyntaxReference,
        texts: impl Iterator<Item = &'a str>,
    ) -> Vec<Vec<HighlightSpan>> {
        if syntax.name == self.syntaxes.find_syntax_plain_text().name {
            return texts.map(plain_spans).collect();
        }
        let mut state = ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        let mut line = String::new();
        texts
            .map(|text| {
                if is_long_line(text) {
                    return Vec::new();
                }
                line.clear();
                line.push_str(text);
                line.push('\n');
                let Ok(operations) = state.parse_line(&line, &self.syntaxes) else {
                    return plain_spans(text);
                };
                let mut spans = Vec::new();
                let mut start = 0;
                for (position, operation) in operations {
                    let position = position.min(text.len());
                    if position > start {
                        push_span(&mut spans, start..position, self.kind(&stack));
                        start = position;
                    }
                    if stack.apply(&operation).is_err() {
                        stack = ScopeStack::new();
                    }
                }
                if text.len() > start {
                    push_span(&mut spans, start..text.len(), self.kind(&stack));
                }
                spans
            })
            .collect()
    }

    fn kind(&self, stack: &ScopeStack) -> TokenKind {
        stack
            .as_slice()
            .iter()
            .rev()
            .find_map(|scope| {
                self.rules
                    .iter()
                    .find(|(rule, _)| rule.is_prefix_of(*scope))
                    .map(|(_, kind)| *kind)
            })
            .unwrap_or(TokenKind::Plain)
    }
}

fn plain_spans(text: &str) -> Vec<HighlightSpan> {
    if text.is_empty() || is_long_line(text) {
        return Vec::new();
    }
    vec![HighlightSpan {
        range: 0..text.len(),
        kind: TokenKind::Plain,
    }]
}

fn push_span(spans: &mut Vec<HighlightSpan>, range: Range<usize>, kind: TokenKind) {
    match spans.last_mut() {
        Some(last) if last.kind == kind && last.range.end == range.start => {
            last.range.end = range.end;
        }
        _ => spans.push(HighlightSpan { range, kind }),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, LazyLock};

    use super::*;
    use crate::diff_view::fixtures::hunk;

    static HIGHLIGHTER: LazyLock<Highlighter> = LazyLock::new(Highlighter::new);

    fn kinds_of<'a>(text: &'a str, spans: &[HighlightSpan]) -> Vec<(&'a str, TokenKind)> {
        spans
            .iter()
            .map(|span| (&text[span.range.clone()], span.kind))
            .collect()
    }

    fn kind_at(text: &str, spans: &[HighlightSpan], needle: &str) -> TokenKind {
        let start = text.find(needle).unwrap();
        spans
            .iter()
            .find(|span| span.range.contains(&start))
            .map(|span| span.kind)
            .unwrap()
    }

    fn assert_covers(text: &str, spans: &[HighlightSpan]) {
        let mut position = 0;
        for span in spans {
            assert_eq!(span.range.start, position);
            assert!(span.range.end > span.range.start);
            assert!(text.is_char_boundary(span.range.end));
            position = span.range.end;
        }
        assert_eq!(position, text.len());
    }

    #[test]
    fn picks_syntaxes_by_name_and_extension() {
        assert_eq!(HIGHLIGHTER.syntax_name("src/main.rs"), "Rust");
        assert_eq!(HIGHLIGHTER.syntax_name("a/b/script.PY"), "Python");
        assert_eq!(HIGHLIGHTER.syntax_name("Makefile"), "Makefile");
        assert_eq!(HIGHLIGHTER.syntax_name("notes.unknownext"), "Plain Text");
    }

    #[test]
    fn detects_syntax_from_a_shebang() {
        let spans = HIGHLIGHTER.highlight_lines("run", &["#!/usr/bin/env python", "x = 'a'"]);
        assert_eq!(kind_at("x = 'a'", &spans[1], "'a'"), TokenKind::String);
    }

    #[test]
    fn maps_scopes_to_semantic_kinds() {
        let lines = [
            "// note",
            "fn compute(value: u32) -> String {",
            "    let text = \"hi\";",
            "    return 42;",
            "}",
        ];
        let spans = HIGHLIGHTER.highlight_lines("lib.rs", &lines);
        assert_eq!(spans.len(), lines.len());
        for (text, line_spans) in lines.iter().zip(&spans) {
            assert_covers(text, line_spans);
        }
        assert_eq!(
            kinds_of(lines[0], &spans[0]),
            vec![("// note", TokenKind::Comment)]
        );
        assert_eq!(kind_at(lines[1], &spans[1], "fn"), TokenKind::Keyword);
        assert_eq!(kind_at(lines[1], &spans[1], "compute"), TokenKind::Function);
        assert_eq!(kind_at(lines[2], &spans[2], "let"), TokenKind::Keyword);
        assert_eq!(kind_at(lines[2], &spans[2], "\"hi\""), TokenKind::String);
        assert_eq!(kind_at(lines[3], &spans[3], "42"), TokenKind::Number);
        assert_eq!(kind_at(lines[4], &spans[4], "}"), TokenKind::Punctuation);
    }

    #[test]
    fn carries_state_across_lines() {
        let lines = ["/* start", "still comment */ let x = 1;"];
        let spans = HIGHLIGHTER.highlight_lines("a.rs", &lines);
        assert_eq!(kind_at(lines[1], &spans[1], "still"), TokenKind::Comment);
        assert_eq!(kind_at(lines[1], &spans[1], "1"), TokenKind::Number);
    }

    #[test]
    fn returns_plain_spans_for_unknown_files() {
        let spans = HIGHLIGHTER.highlight_lines("data.unknownext", &["héllo wörld", ""]);
        assert_eq!(
            spans,
            vec![
                vec![HighlightSpan {
                    range: 0.."héllo wörld".len(),
                    kind: TokenKind::Plain
                }],
                Vec::new(),
            ]
        );
    }

    #[test]
    fn highlights_each_side_of_a_hunk_separately() {
        let hunk = hunk(
            1,
            1,
            &[
                " let a = 1;",
                "-/* open",
                "+let b = 2;",
                " let c = 3;",
                "\\ No newline at end of file",
            ],
        );
        let spans = HIGHLIGHTER.highlight_hunk("x.rs", &hunk);
        assert_eq!(spans.len(), 5);
        assert_eq!(kind_at("/* open", &spans[1], "open"), TokenKind::Comment);
        assert_eq!(kind_at("let b = 2;", &spans[2], "let"), TokenKind::Keyword);
        assert_eq!(kind_at("let c = 3;", &spans[3], "let"), TokenKind::Keyword);
        assert!(spans[4].is_empty());
    }

    #[test]
    fn keeps_spans_on_char_boundaries_with_tabs_and_non_ascii() {
        let lines = ["\tlet s = \"東京🎉\"; // café", "\t\tx"];
        let spans = HIGHLIGHTER.highlight_lines("a.rs", &lines);
        for (text, line_spans) in lines.iter().zip(&spans) {
            assert_covers(text, line_spans);
        }
        assert_eq!(kind_at(lines[0], &spans[0], "東京"), TokenKind::String);
        assert_eq!(kind_at(lines[0], &spans[0], "café"), TokenKind::Comment);
    }

    #[test]
    fn skips_lines_too_long_to_show() {
        let long = "let x = 1;".repeat(1_000);
        let spans = HIGHLIGHTER.highlight_lines("a.rs", &[long.as_str(), "let y = 2;"]);
        assert!(spans[0].is_empty());
        assert_eq!(kind_at("let y = 2;", &spans[1], "let"), TokenKind::Keyword);
        let plain = HIGHLIGHTER.highlight_lines("a.unknownext", &[long.as_str()]);
        assert!(plain[0].is_empty());
    }

    #[test]
    fn highlights_off_the_calling_thread() {
        let highlighter = Arc::new(Highlighter::new());
        let worker = Arc::clone(&highlighter);
        let spans = std::thread::spawn(move || worker.highlight_lines("a.py", &["def f(): pass"]))
            .join()
            .unwrap();
        assert_eq!(
            kind_at("def f(): pass", &spans[0], "def"),
            TokenKind::Keyword
        );
    }
}
