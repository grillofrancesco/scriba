//! Live Markdown: turns one source line into what is displayed.
//!
//! Lines touched by the caret/selection are shown *raw* (markers visible but
//! dimmed); every other line hides its syntax. Each view keeps a mapping from
//! display offsets back to source offsets for hit-testing.

use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    /// Markdown syntax shown on raw lines.
    pub marker: bool,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Para,
    Heading(u8),
    Quote,
    /// A ``` line.
    Fence,
    /// A line inside a fenced code block.
    Code,
    Bullet,
    Task(bool),
    Ordered,
}

#[derive(Clone, Debug)]
struct Seg {
    disp: Range<usize>,
    src: Range<usize>,
    literal: bool,
}

#[derive(Clone, Debug)]
pub struct LineView {
    pub block: Block,
    pub raw: bool,
    pub display: String,
    /// Styled spans over `display`, covering it completely and in order.
    pub spans: Vec<(Range<usize>, Style)>,
    /// Links over `display` with their URL.
    pub links: Vec<(Range<usize>, String)>,
    /// Display offset where a checkbox glyph should be painted.
    pub checkbox_at: Option<usize>,
    /// Display offset of the bullet glyph.
    pub bullet_at: Option<usize>,
    segs: Vec<Seg>,
}

impl LineView {
    /// Maps a display offset back to a source offset (relative to the line).
    pub fn display_to_source(&self, d: usize) -> usize {
        if self.raw {
            return d;
        }
        let mut fallback = 0;
        for s in &self.segs {
            if s.disp.is_empty() {
                continue;
            }
            if d >= s.disp.start && d < s.disp.end {
                return if s.literal {
                    s.src.start + (d - s.disp.start)
                } else if d == s.disp.start {
                    s.src.start
                } else {
                    s.src.end
                };
            }
            if d >= s.disp.end {
                fallback = s.src.end;
            }
        }
        fallback
    }

    /// Maps a source offset (relative to the line) to a display offset.
    pub fn source_to_display(&self, o: usize) -> usize {
        if self.raw {
            return o.min(self.display.len());
        }
        for s in &self.segs {
            if o >= s.src.start && o < s.src.end {
                return if s.literal {
                    s.disp.start + (o - s.src.start)
                } else {
                    s.disp.start
                };
            }
        }
        self.display.len()
    }
}

struct Builder {
    raw: bool,
    src: String,
    display: String,
    spans: Vec<(Range<usize>, Style)>,
    links: Vec<(Range<usize>, String)>,
    segs: Vec<Seg>,
}

impl Builder {
    fn push_span(&mut self, len: usize, style: Style) {
        if len == 0 {
            return;
        }
        let start = self.display.len() - len;
        if let Some((r, s)) = self.spans.last_mut()
            && *s == style
            && r.end == start
        {
            r.end = start + len;
            return;
        }
        self.spans.push((start..start + len, style));
    }

    /// Visible source text.
    fn literal(&mut self, src: Range<usize>, style: Style) {
        if src.is_empty() {
            return;
        }
        let d0 = self.display.len();
        let text = self.src[src.clone()].to_string();
        self.display.push_str(&text);
        self.segs.push(Seg {
            disp: d0..self.display.len(),
            src,
            literal: true,
        });
        self.push_span(text.len(), style);
    }

    /// Markdown syntax: dimmed on raw lines, hidden otherwise.
    fn marker(&mut self, src: Range<usize>, style: Style) {
        if src.is_empty() {
            return;
        }
        if self.raw {
            self.literal(
                src,
                Style {
                    marker: true,
                    ..style
                },
            );
        } else {
            let d = self.display.len();
            self.segs.push(Seg {
                disp: d..d,
                src,
                literal: false,
            });
        }
    }

    /// Syntax replaced by another glyph on rendered lines.
    fn replace(&mut self, src: Range<usize>, with: &str, style: Style) {
        if self.raw {
            return self.literal(
                src,
                Style {
                    marker: true,
                    ..style
                },
            );
        }
        let d0 = self.display.len();
        self.display.push_str(with);
        self.segs.push(Seg {
            disp: d0..self.display.len(),
            src,
            literal: false,
        });
        self.push_span(with.len(), style);
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Detects which lines are fences / inside code blocks.
pub fn code_state(lines: &[&str]) -> Vec<Option<Block>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut in_code = false;
    for l in lines {
        if l.trim_start().starts_with("```") {
            in_code = !in_code;
            out.push(Some(Block::Fence));
        } else if in_code {
            out.push(Some(Block::Code));
        } else {
            out.push(None);
        }
    }
    out
}

/// Builds the view of one line. `code` comes from [`code_state`].
pub fn render_line(line: &str, raw: bool, code: Option<Block>) -> LineView {
    let mut b = Builder {
        raw,
        src: line.to_string(),
        display: String::new(),
        spans: Vec::new(),
        links: Vec::new(),
        segs: Vec::new(),
    };
    let mut checkbox_at = None;
    let mut bullet_at = None;
    let ind = indent_of(line);
    let code_style = Style {
        code: true,
        ..Default::default()
    };

    let block = match code {
        Some(Block::Fence) => {
            if raw {
                b.literal(
                    0..line.len(),
                    Style {
                        marker: true,
                        code: true,
                        ..Default::default()
                    },
                );
            } else {
                // show only the language tag, muted
                let lang_start = line.find("```").map(|i| i + 3).unwrap_or(line.len());
                b.marker(0..lang_start, code_style);
                b.literal(
                    lang_start..line.len(),
                    Style {
                        muted: true,
                        code: true,
                        ..Default::default()
                    },
                );
            }
            Block::Fence
        }
        Some(_) => {
            b.literal(0..line.len(), code_style);
            Block::Code
        }
        None => {
            let rest = &line[ind..];
            let hashes = rest.chars().take_while(|&c| c == '#').count();
            if ind == 0 && (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ') {
                b.marker(
                    0..hashes + 1,
                    Style {
                        bold: true,
                        ..Default::default()
                    },
                );
                inline(
                    &mut b,
                    hashes + 1..line.len(),
                    Style {
                        bold: true,
                        ..Default::default()
                    },
                );
                Block::Heading(hashes as u8)
            } else if rest.starts_with('>') {
                let mlen = if rest[1..].starts_with(' ') { 2 } else { 1 };
                b.marker(0..ind + mlen, Style::default());
                inline(
                    &mut b,
                    ind + mlen..line.len(),
                    Style {
                        muted: true,
                        ..Default::default()
                    },
                );
                Block::Quote
            } else if let Some(bullet) = ["- ", "* ", "+ "].iter().find(|p| rest.starts_with(**p)) {
                let after = &rest[bullet.len()..];
                let task = ["[ ] ", "[x] ", "[X] "]
                    .iter()
                    .find(|t| after.starts_with(**t) || after == t.trim_end());
                b.literal(0..ind, Style::default());
                if let Some(t) = task {
                    let checked = t.as_bytes()[1] != b' ';
                    let mlen = bullet.len() + t.len().min(after.len());
                    checkbox_at = Some(b.display.len());
                    // en spaces leave room for the painted checkbox
                    b.replace(ind..ind + mlen, "\u{2002}\u{2002}", Style::default());
                    let s = Style {
                        strike: checked,
                        muted: checked,
                        ..Default::default()
                    };
                    inline(&mut b, ind + mlen..line.len(), s);
                    Block::Task(checked)
                } else {
                    bullet_at = Some(b.display.len());
                    b.replace(
                        ind..ind + bullet.len(),
                        "\u{2002}\u{2002}",
                        Style::default(),
                    );
                    inline(&mut b, ind + bullet.len()..line.len(), Style::default());
                    Block::Bullet
                }
            } else if let Some(n) = ordered_marker(rest) {
                b.literal(0..ind, Style::default());
                b.literal(
                    ind..ind + n,
                    Style {
                        muted: true,
                        ..Default::default()
                    },
                );
                inline(&mut b, ind + n..line.len(), Style::default());
                Block::Ordered
            } else {
                inline(&mut b, 0..line.len(), Style::default());
                Block::Para
            }
        }
    };

    LineView {
        block,
        raw,
        display: b.display,
        spans: b.spans,
        links: b.links,
        checkbox_at,
        bullet_at,
        segs: b.segs,
    }
}

fn ordered_marker(rest: &str) -> Option<usize> {
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let after = &rest[digits..];
    (after.starts_with(". ") || after.starts_with(") ")).then_some(digits + 2)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

/// Finds the closing delimiter for an emphasis run starting after `open`.
fn find_close(s: &str, from: usize, delim: &str) -> Option<usize> {
    let mut i = from;
    while let Some(pos) = s[i..].find(delim) {
        let at = i + pos;
        let prev = s[..at].chars().next_back();
        let next = s[at + delim.len()..].chars().next();
        let single = delim.len() == 1;
        let doubled = single && (next == delim.chars().next() || prev == delim.chars().next());
        if at > from && prev.is_some_and(|c| !c.is_whitespace()) && !doubled {
            if delim.starts_with('_') && next.is_some_and(is_word) {
                i = at + delim.len();
                continue;
            }
            return Some(at);
        }
        i = at + delim.len();
        if i >= s.len() {
            break;
        }
    }
    None
}

enum Match {
    Code(usize),
    Link {
        mid: usize,
        end: usize,
    },
    Emph {
        len: usize,
        close: usize,
        style: fn(Style) -> Style,
    },
}

fn bold(s: Style) -> Style {
    Style { bold: true, ..s }
}
fn italic(s: Style) -> Style {
    Style { italic: true, ..s }
}
fn strike(s: Style) -> Style {
    Style { strike: true, ..s }
}

/// What syntax (if any) starts at `i` in `s` (already cut at the range end).
fn match_at(s: &str, i: usize) -> Option<Match> {
    let rest = &s[i..];
    if rest.starts_with('`') {
        let close = s[i + 1..].find('`').map(|p| i + 1 + p)?;
        return (close > i + 1).then_some(Match::Code(close));
    }
    if rest.starts_with('[') {
        let mid = s[i..].find("](").map(|p| i + p)?;
        let end = s[mid + 2..].find(')').map(|p| mid + 2 + p)?;
        let url = &s[mid + 2..end];
        return (mid > i + 1 && !url.is_empty() && !url.contains(' '))
            .then_some(Match::Link { mid, end });
    }
    const DELIMS: [(&str, fn(Style) -> Style); 5] = [
        ("**", bold),
        ("__", bold),
        ("~~", strike),
        ("*", italic),
        ("_", italic),
    ];
    for (delim, style) in DELIMS {
        if !rest.starts_with(delim) {
            continue;
        }
        let open_end = i + delim.len();
        if s[open_end..].chars().next().is_none_or(char::is_whitespace) {
            continue;
        }
        if delim.starts_with('_') && s[..i].chars().next_back().is_some_and(is_word) {
            continue;
        }
        if let Some(close) = find_close(s, open_end, delim) {
            return Some(Match::Emph {
                len: delim.len(),
                close,
                style,
            });
        }
    }
    None
}

/// Inline syntax over `range` of the source.
fn inline(b: &mut Builder, range: Range<usize>, base: Style) {
    let src = b.src.clone();
    let s = &src[..range.end];
    let mut i = range.start;
    let mut lit_start = i;
    while i < range.end {
        let Some(m) = match_at(s, i) else {
            i += s[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            continue;
        };
        if lit_start < i {
            b.literal(lit_start..i, base);
        }
        match m {
            Match::Code(close) => {
                let st = Style { code: true, ..base };
                b.marker(i..i + 1, st);
                b.literal(i + 1..close, st);
                b.marker(close..close + 1, st);
                i = close + 1;
            }
            Match::Link { mid, end } => {
                let st = Style { link: true, ..base };
                b.marker(i..i + 1, st);
                let d0 = b.display.len();
                inline(b, i + 1..mid, st);
                let d1 = b.display.len();
                b.links.push((d0..d1, s[mid + 2..end].to_string()));
                b.marker(
                    mid..end + 1,
                    Style {
                        link: true,
                        muted: true,
                        ..base
                    },
                );
                i = end + 1;
            }
            Match::Emph { len, close, style } => {
                let st = style(base);
                b.marker(i..i + len, st);
                inline(b, i + len..close, st);
                b.marker(close..close + len, st);
                i = close + len;
            }
        }
        lit_start = i;
    }
    if lit_start < range.end {
        b.literal(lit_start..range.end, base);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disp(l: &str) -> String {
        render_line(l, false, None).display
    }

    #[test]
    fn hides_syntax() {
        assert_eq!(disp("# Title"), "Title");
        assert_eq!(disp("some **bold** and *it*"), "some bold and it");
        assert_eq!(disp("a `code` b"), "a code b");
        assert_eq!(disp("see [site](https://x.y) ok"), "see site ok");
        assert_eq!(disp("~~gone~~"), "gone");
        assert_eq!(disp("snake_case_name"), "snake_case_name");
        assert_eq!(disp("2 * 3 * 4"), "2 * 3 * 4");
        assert_eq!(disp("> quote"), "quote");
    }

    #[test]
    fn raw_keeps_everything() {
        let v = render_line("# **x**", true, None);
        assert_eq!(v.display, "# **x**");
        assert!(v.spans.iter().any(|(_, s)| s.marker));
    }

    #[test]
    fn lists_and_tasks() {
        let v = render_line("- [x] done", false, None);
        assert_eq!(v.block, Block::Task(true));
        assert_eq!(v.display, "\u{2002}\u{2002}done");
        assert_eq!(v.checkbox_at, Some(0));
        let v = render_line("  - item", false, None);
        assert_eq!(v.block, Block::Bullet);
        assert_eq!(render_line("3. x", false, None).block, Block::Ordered);
    }

    #[test]
    fn mapping() {
        let v = render_line("a **b** c", false, None);
        assert_eq!(v.display, "a b c");
        assert_eq!(v.display_to_source(0), 0);
        assert_eq!(v.display_to_source(2), 4); // 'b'
        assert_eq!(v.display_to_source(4), 8); // 'c'
        assert_eq!(v.display_to_source(5), 9);
        assert_eq!(v.source_to_display(4), 2);
    }

    #[test]
    fn spans_cover_display() {
        for l in ["x **y** `z` [a](b) ~~c~~ _d_", "# h", "- [ ] t", "plain"] {
            let v = render_line(l, false, None);
            let mut at = 0;
            for (r, _) in &v.spans {
                assert_eq!(r.start, at, "{l}");
                at = r.end;
            }
            assert_eq!(at, v.display.len(), "{l}");
        }
    }

    #[test]
    fn code_blocks() {
        let lines = ["```rust", "let *x* = 1;", "```", "*y*"];
        let st = code_state(&lines);
        assert_eq!(
            render_line(lines[1], false, st[1].clone()).display,
            "let *x* = 1;"
        );
        assert_eq!(render_line(lines[0], false, st[0].clone()).display, "rust");
        assert_eq!(render_line(lines[3], false, st[3].clone()).display, "y");
    }
}
