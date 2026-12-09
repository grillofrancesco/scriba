//! Pure text-editing model: text, selection, undo/redo and IDE-style line
//! operations. No GPUI types here so it is unit-testable.

use super::markdown::task_marker;
use std::ops::Range;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
    pub fn reversed(&self) -> bool {
        self.head < self.anchor
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Insert,
    Delete,
    Other,
}

#[derive(Clone, Debug)]
struct Snapshot {
    text: String,
    sel: Selection,
}

const UNDO_LIMIT: usize = 300;
const COALESCE: Duration = Duration::from_millis(900);

#[derive(Debug)]
pub struct Buffer {
    text: String,
    pub sel: Selection,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<(EditKind, Instant)>,
    /// Bumped on every text change.
    pub version: u64,
    /// Remembered x position for vertical movement.
    pub goal_x: Option<f32>,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl Buffer {
    pub fn new(text: String) -> Self {
        Self {
            text,
            sel: Selection::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            version: 0,
            goal_x: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Replaces the whole text from outside (e.g. remote update), keeping the
    /// caret where it was (clamped). Clears history.
    pub fn reset_text(&mut self, text: String) {
        let clamp = |o: usize| self.floor_boundary_in(&text, o.min(text.len()));
        let sel = Selection {
            anchor: clamp(self.sel.anchor),
            head: clamp(self.sel.head),
        };
        self.text = text;
        self.sel = sel;
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.version += 1;
    }

    fn floor_boundary_in(&self, text: &str, mut o: usize) -> usize {
        while o > 0 && !text.is_char_boundary(o) {
            o -= 1;
        }
        o
    }

    pub fn cursor(&self) -> usize {
        self.sel.head
    }

    // ----- history ---------------------------------------------------------

    fn checkpoint(&mut self, kind: EditKind) {
        let now = Instant::now();
        let coalesce = matches!(self.last_edit, Some((k, t)) if k == kind && kind != EditKind::Other && now - t < COALESCE);
        if !coalesce {
            self.undo.push(Snapshot {
                text: self.text.clone(),
                sel: self.sel,
            });
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit = Some((kind, now));
    }

    /// Ends the current coalescing group (e.g. after the caret moves).
    pub fn break_undo_group(&mut self) {
        self.last_edit = None;
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else {
            return false;
        };
        self.redo.push(Snapshot {
            text: std::mem::replace(&mut self.text, s.text),
            sel: self.sel,
        });
        self.sel = s.sel;
        self.last_edit = None;
        self.version += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else {
            return false;
        };
        self.undo.push(Snapshot {
            text: std::mem::replace(&mut self.text, s.text),
            sel: self.sel,
        });
        self.sel = s.sel;
        self.last_edit = None;
        self.version += 1;
        true
    }

    // ----- primitive edit --------------------------------------------------

    /// Replaces `range` with `new`, putting the caret after the inserted text.
    pub fn edit(&mut self, range: Range<usize>, new: &str, kind: EditKind) {
        self.checkpoint(kind);
        self.text.replace_range(range.clone(), new);
        self.sel = Selection::caret(range.start + new.len());
        self.goal_x = None;
        self.renumber_lists();
        self.version += 1;
    }

    /// Edit that keeps an explicit selection afterwards.
    fn edit_with_sel(&mut self, range: Range<usize>, new: &str, sel: Selection) {
        self.checkpoint(EditKind::Other);
        self.text.replace_range(range, new);
        self.sel = sel;
        self.goal_x = None;
        self.renumber_lists();
        self.version += 1;
    }

    /// Renumbers ordered lists so every item is the previous one + 1 (the
    /// first item keeps its number), after an item is added, removed or
    /// moved. Part of the edit's undo step; keeps the selection in place.
    ///
    /// A list is a run of `N. ` / `N) ` lines at the same indentation;
    /// deeper lines (nested lists, bullets) don't interrupt it, while a
    /// blank line, a shallower line or other text at its indentation ends
    /// it. Code blocks are left alone.
    fn renumber_lists(&mut self) {
        let mut fixes: Vec<(Range<usize>, String)> = Vec::new();
        // (indent, expected next number) of the open lists, outermost first
        let mut open: Vec<(usize, u64)> = Vec::new();
        let mut in_fence = false;
        let mut at = 0;
        for line in self.text.split('\n') {
            let start = at;
            at += line.len() + 1;
            let body = line.trim_start_matches([' ', '\t']);
            if body.starts_with("```") {
                in_fence = !in_fence;
                open.clear();
                continue;
            }
            if in_fence {
                continue;
            }
            if body.is_empty() {
                open.clear();
                continue;
            }
            let indent = line.len() - body.len();
            while open.last().is_some_and(|(i, _)| *i > indent) {
                open.pop();
            }
            match ordered_number(body) {
                Some((digits, n)) => match open.last_mut() {
                    Some((i, next)) if *i == indent => {
                        if n != *next {
                            let at = start + indent;
                            fixes.push((at..at + digits, next.to_string()));
                        }
                        *next += 1;
                    }
                    _ => open.push((indent, n + 1)),
                },
                None => {
                    if open.last().is_some_and(|(i, _)| *i == indent) {
                        open.pop();
                    }
                }
            }
        }
        // back to front, so the earlier ranges stay valid
        for (r, new) in fixes.into_iter().rev() {
            let delta = new.len() as isize - r.len() as isize;
            let fix = |p: usize| {
                if p >= r.end {
                    p.saturating_add_signed(delta)
                } else if p > r.start {
                    p.min(r.start + new.len())
                } else {
                    p
                }
            };
            self.sel = Selection {
                anchor: fix(self.sel.anchor),
                head: fix(self.sel.head),
            };
            self.text.replace_range(r, &new);
        }
    }

    pub fn insert(&mut self, s: &str) {
        let kind = if s.contains('\n') || s.len() > 1 && s.trim().is_empty() {
            EditKind::Other
        } else {
            EditKind::Insert
        };
        self.edit(self.sel.range(), s, kind);
        // a space ends a typing group so undo works word by word
        if s == " " {
            self.break_undo_group();
            self.expand_task_shorthand();
        }
    }

    /// Typing `[ ] ` at the start of a line normalizes it to the `[] ` task
    /// marker.
    fn expand_task_shorthand(&mut self) {
        let c = self.cursor();
        let ls = self.line_start(c);
        let head = &self.text[ls..c];
        let indent = head.len() - head.trim_start_matches([' ', '\t']).len();
        if &head[indent..] == "[ ] " {
            let at = ls + indent;
            self.edit(at..c, "[] ", EditKind::Other);
        }
    }

    // ----- boundaries ------------------------------------------------------

    pub fn prev_grapheme(&self, o: usize) -> usize {
        self.text[..o]
            .grapheme_indices(true)
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    pub fn next_grapheme(&self, o: usize) -> usize {
        self.text[o..]
            .graphemes(true)
            .next()
            .map(|g| o + g.len())
            .unwrap_or(self.text.len())
    }

    pub fn prev_word(&self, o: usize) -> usize {
        let before = &self.text[..o];
        let trimmed = before.trim_end_matches(|c: char| c.is_whitespace() && c != '\n');
        if trimmed.len() < before.len() && trimmed.ends_with('\n') {
            return trimmed.len();
        }
        if trimmed.is_empty() {
            return 0;
        }
        let last = trimmed.chars().next_back().unwrap();
        if last == '\n' {
            return trimmed.len() - 1;
        }
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let class = is_word(last);
        let mut idx = trimmed.len();
        for (i, c) in trimmed.char_indices().rev() {
            if c.is_whitespace() || is_word(c) != class {
                break;
            }
            idx = i;
        }
        idx
    }

    pub fn next_word(&self, o: usize) -> usize {
        let after = &self.text[o..];
        let skipped = after.len()
            - after
                .trim_start_matches(|c: char| c.is_whitespace() && c != '\n')
                .len();
        let rest = &after[skipped..];
        let Some(first) = rest.chars().next() else {
            return self.text.len();
        };
        if first == '\n' {
            return o + skipped + if skipped == 0 { 1 } else { 0 };
        }
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let class = is_word(first);
        let mut end = rest.len();
        for (i, c) in rest.char_indices() {
            if c.is_whitespace() || is_word(c) != class {
                end = i;
                break;
            }
        }
        o + skipped + end
    }

    pub fn line_start(&self, o: usize) -> usize {
        self.text[..o].rfind('\n').map(|i| i + 1).unwrap_or(0)
    }

    pub fn line_end(&self, o: usize) -> usize {
        self.text[o..]
            .find('\n')
            .map(|i| o + i)
            .unwrap_or(self.text.len())
    }

    // ----- movement --------------------------------------------------------

    pub fn move_to(&mut self, o: usize, extend: bool) {
        if extend {
            self.sel.head = o;
        } else {
            self.sel = Selection::caret(o);
        }
        self.break_undo_group();
    }

    pub fn select_all(&mut self) {
        self.sel = Selection {
            anchor: 0,
            head: self.text.len(),
        };
    }

    // ----- deletion --------------------------------------------------------

    pub fn backspace(&mut self, by_word: bool) {
        if !self.sel.is_empty() {
            return self.edit(self.sel.range(), "", EditKind::Delete);
        }
        let c = self.cursor();
        if c == 0 {
            return;
        }
        let start = if by_word {
            self.prev_word(c)
        } else {
            self.prev_grapheme(c)
        };
        self.edit(start..c, "", EditKind::Delete);
    }

    pub fn delete_forward(&mut self, by_word: bool) {
        if !self.sel.is_empty() {
            return self.edit(self.sel.range(), "", EditKind::Delete);
        }
        let c = self.cursor();
        if c == self.text.len() {
            return;
        }
        let end = if by_word {
            self.next_word(c)
        } else {
            self.next_grapheme(c)
        };
        self.edit(c..end, "", EditKind::Delete);
    }

    // ----- line operations -------------------------------------------------

    /// Range of whole lines touched by the selection: (start of first line,
    /// end of last line, excluding its newline).
    fn selected_lines(&self) -> Range<usize> {
        let r = self.sel.range();
        let mut end = r.end;
        // a selection ending at column 0 doesn't include that line
        if !r.is_empty() && end > 0 && self.text.as_bytes()[end - 1] == b'\n' {
            end -= 1;
        }
        self.line_start(r.start)..self.line_end(end.max(r.start))
    }

    /// Ctrl+Shift+Up/Down.
    pub fn move_lines(&mut self, up: bool) {
        let block = self.selected_lines();
        if up {
            if block.start == 0 {
                return;
            }
            let prev_start = self.line_start(block.start - 1);
            let prev = self.text[prev_start..block.start - 1].to_string();
            let cur = self.text[block.clone()].to_string();
            let replacement = format!("{cur}\n{prev}");
            let delta = block.start - prev_start;
            let sel = Selection {
                anchor: self.sel.anchor - delta,
                head: self.sel.head - delta,
            };
            self.edit_with_sel(prev_start..block.end, &replacement, sel);
        } else {
            if block.end >= self.text.len() {
                return;
            }
            let next_end = self.line_end(block.end + 1);
            let next = self.text[block.end + 1..next_end].to_string();
            let cur = self.text[block.clone()].to_string();
            let replacement = format!("{next}\n{cur}");
            let delta = next.len() + 1;
            let sel = Selection {
                anchor: self.sel.anchor + delta,
                head: self.sel.head + delta,
            };
            self.edit_with_sel(block.start..next_end, &replacement, sel);
        }
    }

    /// Shift+Alt+Up/Down.
    pub fn duplicate_lines(&mut self, up: bool) {
        let block = self.selected_lines();
        let cur = self.text[block.clone()].to_string();
        let insert_at = block.end;
        let inserted = format!("\n{cur}");
        let sel = if up {
            self.sel
        } else {
            let delta = inserted.len();
            Selection {
                anchor: self.sel.anchor + delta,
                head: self.sel.head + delta,
            }
        };
        self.edit_with_sel(insert_at..insert_at, &inserted, sel);
    }

    /// Ctrl+L: select the current line; repeating extends to the next one.
    pub fn select_line(&mut self) {
        let r = self.sel.range();
        let full_line_sel = !r.is_empty()
            && r.start == self.line_start(r.start)
            && (r.end == self.text.len() || self.text.as_bytes()[r.end - 1] == b'\n');
        let start = self.line_start(r.start);
        let end = if full_line_sel && r.end == self.text.len() {
            r.end
        } else {
            let le = self.line_end(r.end);
            if le < self.text.len() { le + 1 } else { le }
        };
        self.sel = Selection {
            anchor: start,
            head: end,
        };
        self.break_undo_group();
    }

    /// Text of the lines under the caret (for copy/cut with no selection).
    pub fn current_line_with_newline(&self) -> (Range<usize>, String) {
        let s = self.line_start(self.cursor());
        let e = self.line_end(self.cursor());
        let range_end = if e < self.text.len() { e + 1 } else { e };
        let mut t = self.text[s..e].to_string();
        t.push('\n');
        (s..range_end, t)
    }

    /// Enter: newline that continues lists / tasks / quotes.
    pub fn newline(&mut self) {
        let c = self.sel.range().start;
        let ls = self.line_start(c);
        let line = self.text[ls..self.line_end(c)].to_string();
        let prefix = list_prefix(&line);
        if let Some((prefix, marker_len)) = prefix {
            // empty item: Enter removes the marker instead
            if line.len() == marker_len && self.sel.is_empty() && c == ls + line.len() {
                self.edit(ls..ls + marker_len, "", EditKind::Other);
                return;
            }
            let ins = format!("\n{prefix}");
            self.edit(self.sel.range(), &ins, EditKind::Other);
        } else {
            self.edit(self.sel.range(), "\n", EditKind::Other);
        }
    }

    /// Tab / Shift+Tab: indent or outdent the selected lines by two spaces.
    pub fn indent(&mut self, outdent: bool) {
        let block = self.selected_lines();
        let on_list = self.text[block.clone()]
            .lines()
            .any(|l| list_prefix(l).is_some());
        if !outdent && self.sel.is_empty() && !on_list {
            return self.edit(self.sel.range(), "  ", EditKind::Insert);
        }
        let mut out = String::new();
        let mut shift_first = 0isize;
        let mut total = 0isize;
        for (i, l) in self.text[block.clone()].split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            if outdent {
                let n = l.len() - l.trim_start_matches(' ').len();
                let n = n.min(2);
                out.push_str(&l[n..]);
                total -= n as isize;
                if i == 0 {
                    shift_first = -(n as isize);
                }
            } else {
                out.push_str("  ");
                out.push_str(l);
                total += 2;
                if i == 0 {
                    shift_first = 2;
                }
            }
        }
        let r = self.sel.range();
        let adj = |o: usize, d: isize| ((o as isize) + d).max(block.start as isize) as usize;
        let (a, h) = if self.sel.reversed() {
            (r.end, r.start)
        } else {
            (r.start, r.end)
        };
        let sel = if self.sel.is_empty() {
            Selection::caret(adj(r.start, shift_first))
        } else {
            let na = if a == r.start {
                adj(a, shift_first)
            } else {
                adj(a, total)
            };
            let nh = if h == r.start {
                adj(h, shift_first)
            } else {
                adj(h, total)
            };
            Selection {
                anchor: na,
                head: nh,
            }
        };
        self.edit_with_sel(block, &out, sel);
    }

    /// Wraps the selection in `marker` (Ctrl+B / Ctrl+I), or unwraps it.
    pub fn toggle_wrap(&mut self, marker: &str) {
        let r = self.sel.range();
        let m = marker.len();
        if r.start >= m
            && r.end + m <= self.text.len()
            && &self.text[r.start - m..r.start] == marker
            && &self.text[r.end..r.end + m] == marker
        {
            let inner = self.text[r.clone()].to_string();
            let sel = Selection {
                anchor: r.start - m,
                head: r.end - m,
            };
            self.edit_with_sel(r.start - m..r.end + m, &inner, sel);
        } else {
            let inner = self.text[r.clone()].to_string();
            let sel = Selection {
                anchor: r.start + m,
                head: r.end + m,
            };
            self.edit_with_sel(r.clone(), &format!("{marker}{inner}{marker}"), sel);
        }
    }

    /// Toggles a `[]` / `[x]` checkbox on the line containing `o`.
    pub fn toggle_task_at(&mut self, o: usize) -> bool {
        let ls = self.line_start(o);
        let line = &self.text[ls..self.line_end(o)];
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let Some((_, checked)) = task_marker(&line[indent..]) else {
            return false;
        };
        // `[]` <-> `[x]`: one byte appears / disappears after the `[`
        let at = ls + indent + 1;
        let (range, repl, delta) = if checked {
            (at..at + 1, "", -1isize)
        } else {
            (at..at, "x", 1)
        };
        let shift = |p: usize| {
            if p > at {
                p.saturating_add_signed(delta)
            } else {
                p
            }
        };
        let sel = Selection {
            anchor: shift(self.sel.anchor),
            head: shift(self.sel.head),
        };
        self.edit_with_sel(range, repl, sel);
        true
    }
}

/// `N. ` / `N) ` at the start of `body` (no indentation): (digit count, N).
fn ordered_number(body: &str) -> Option<(usize, u64)> {
    let digits = body.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let after = &body[digits..];
    if !(after.starts_with(". ") || after.starts_with(") ")) {
        return None;
    }
    Some((digits, body[..digits].parse().ok()?))
}

/// For list-like lines returns (prefix to repeat on Enter, length of the
/// current line's marker including indentation).
pub fn list_prefix(line: &str) -> Option<(String, usize)> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = &line[..indent_len];
    let rest = &line[indent_len..];
    if let Some((mlen, _)) = task_marker(rest) {
        return Some((format!("{indent}[] "), indent_len + mlen));
    }
    for b in ["- ", "* ", "+ "] {
        if rest.starts_with(b) {
            return Some((format!("{indent}{b}"), indent_len + b.len()));
        }
    }
    if let Some(after) = rest.strip_prefix("> ") {
        let _ = after;
        return Some((format!("{indent}> "), indent_len + 2));
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 10 {
        let after = &rest[digits..];
        for d in [". ", ") "] {
            if after.starts_with(d) {
                let n: u64 = rest[..digits].parse().ok()?;
                return Some((
                    format!("{indent}{}{d}", n + 1),
                    indent_len + digits + d.len(),
                ));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(text: &str, a: usize, h: usize) -> Buffer {
        let mut b = Buffer::new(text.into());
        b.sel = Selection { anchor: a, head: h };
        b
    }

    #[test]
    fn move_line_down_and_up() {
        let mut b = buf("one\ntwo\nthree", 1, 1);
        b.move_lines(false);
        assert_eq!(b.text(), "two\none\nthree");
        assert_eq!(b.cursor(), 5);
        b.move_lines(false);
        assert_eq!(b.text(), "two\nthree\none");
        b.move_lines(false); // already last
        assert_eq!(b.text(), "two\nthree\none");
        b.move_lines(true);
        assert_eq!(b.text(), "two\none\nthree");
        assert_eq!(b.cursor(), 5);
        b.undo();
        assert_eq!(b.text(), "two\nthree\none");
    }

    #[test]
    fn move_multiple_lines() {
        let mut b = buf("a\nb\nc\nd", 2, 5); // "b\nc" selected
        b.move_lines(true);
        assert_eq!(b.text(), "b\nc\na\nd");
        assert_eq!(b.sel.range(), 0..3);
    }

    #[test]
    fn duplicate() {
        let mut b = buf("x\ny", 0, 0);
        b.duplicate_lines(false);
        assert_eq!(b.text(), "x\nx\ny");
        assert_eq!(b.cursor(), 2);
        let mut b = buf("x\ny", 2, 2);
        b.duplicate_lines(true);
        assert_eq!(b.text(), "x\ny\ny");
        assert_eq!(b.cursor(), 2);
    }

    #[test]
    fn select_line_extends() {
        let mut b = buf("aa\nbb\ncc", 1, 1);
        b.select_line();
        assert_eq!(b.sel.range(), 0..3);
        b.select_line();
        assert_eq!(b.sel.range(), 0..6);
        b.select_line();
        assert_eq!(b.sel.range(), 0..8);
    }

    #[test]
    fn list_continuation() {
        let mut b = buf("- item", 6, 6);
        b.newline();
        assert_eq!(b.text(), "- item\n- ");
        b.newline(); // empty item ends the list
        assert_eq!(b.text(), "- item\n");
        let mut b = buf("1. a", 4, 4);
        b.newline();
        assert_eq!(b.text(), "1. a\n2. ");
        let mut b = buf("[x] done", 8, 8);
        b.newline();
        assert_eq!(b.text(), "[x] done\n[] ");
        b.newline(); // empty task ends the list
        assert_eq!(b.text(), "[x] done\n");
    }

    #[test]
    fn ordered_lists_renumber() {
        // Enter in the middle shifts the following items
        let mut b = buf("1. a\n2. b\n3. c", 4, 4);
        b.newline();
        assert_eq!(b.text(), "1. a\n2. \n3. b\n4. c");
        assert_eq!(b.cursor(), 8);
        // removing an item closes the gap
        let mut b = buf("1. a\n2. b\n3. c", 4, 9);
        b.backspace(false);
        assert_eq!(b.text(), "1. a\n2. c");
        // the first item sets the start; nested lists count on their own
        let mut b = buf("4. a\n  1. x\n    - y\n  5. z\n9. b", 0, 0);
        b.insert("");
        assert_eq!(b.text(), "4. a\n  1. x\n    - y\n  2. z\n5. b");
        // a blank line or text at the same level starts a new list
        let mut b = buf("1. a\n\n7. b\npara\n3) c", 0, 0);
        b.insert("");
        assert_eq!(b.text(), "1. a\n\n7. b\npara\n3) c");
        // 9 -> 10 grows the line; the caret after it follows
        let mut b = buf("8. a\n9. b\n1. c", 14, 14);
        b.insert("!");
        assert_eq!(b.text(), "8. a\n9. b\n10. c!");
        assert_eq!(b.cursor(), 16);
        // all in one undo step
        b.undo();
        assert_eq!(b.text(), "8. a\n9. b\n1. c");
    }

    #[test]
    fn undo_coalesces_typing() {
        let mut b = Buffer::default();
        for c in ["h", "e", "y"] {
            b.insert(c);
        }
        b.insert(" ");
        b.insert("x");
        assert_eq!(b.text(), "hey x");
        b.undo();
        assert_eq!(b.text(), "hey ");
        b.undo();
        assert_eq!(b.text(), "");
        b.redo();
        assert_eq!(b.text(), "hey ");
    }

    #[test]
    fn words() {
        let b = Buffer::new("hello  world.foo".into());
        assert_eq!(b.next_word(0), 5);
        assert_eq!(b.next_word(5), 12);
        assert_eq!(b.prev_word(16), 13);
        assert_eq!(b.prev_word(7), 0);
    }

    #[test]
    fn toggles() {
        let mut b = buf("[] a", 4, 4);
        assert!(b.toggle_task_at(0));
        assert_eq!(b.text(), "[x] a");
        assert_eq!(b.cursor(), 5);
        assert!(b.toggle_task_at(0));
        assert_eq!(b.text(), "[] a");
        assert_eq!(b.cursor(), 4);
        assert!(!buf("- [ ] a", 0, 0).toggle_task_at(0));
        let mut b = buf("word", 0, 4);
        b.toggle_wrap("**");
        assert_eq!(b.text(), "**word**");
        assert_eq!(b.sel.range(), 2..6);
        b.toggle_wrap("**");
        assert_eq!(b.text(), "word");
    }

    #[test]
    fn task_shorthand() {
        for (typed, want) in [
            ("[]", "[] "),
            ("[ ]", "[] "),
            ("  [ ]", "  [] "),
            ("- []", "- [] "),
        ] {
            let mut b = buf(typed, typed.len(), typed.len());
            b.insert(" ");
            assert_eq!(b.text(), want, "{typed}");
            assert_eq!(b.cursor(), want.len());
        }
        // only at the start of a line
        let mut b = buf("a []", 4, 4);
        b.insert(" ");
        assert_eq!(b.text(), "a [] ");
    }

    #[test]
    fn indent_lines() {
        let mut b = buf("- a\n- b", 0, 7);
        b.indent(false);
        assert_eq!(b.text(), "  - a\n  - b");
        b.indent(true);
        assert_eq!(b.text(), "- a\n- b");
    }
}
