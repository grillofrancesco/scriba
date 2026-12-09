//! The GPUI editor: an entity holding a [`Buffer`] plus a custom element that
//! lays out each line with live Markdown and paints text, selection, caret,
//! checkboxes and the scrollbar.

use super::buffer::{Buffer, EditKind, Selection};
use super::markdown::{Block, LineView, Style, TASK_PAD, code_state, render_line};
use crate::theme;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, FontStyle, FontWeight,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollDelta, ScrollWheelEvent,
    StrikethroughStyle, Style as GStyle, TextAlign, TextRun, UTF16Selection, UnderlineStyle,
    Window, WrappedLine, actions, div, fill, font, point, prelude::*, px, quad, relative, size,
};
use std::ops::Range;
use std::time::{Duration, Instant};

actions!(
    editor,
    [
        Backspace,
        DeleteWordLeft,
        Delete,
        DeleteWordRight,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        Home,
        End,
        DocStart,
        DocEnd,
        PageUp,
        PageDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        SelectDocStart,
        SelectDocEnd,
        SelectAll,
        Newline,
        Tab,
        Outdent,
        Undo,
        Redo,
        Copy,
        Cut,
        Paste,
        MoveLineUp,
        MoveLineDown,
        DuplicateLineUp,
        DuplicateLineDown,
        SelectLine,
        Bold,
        Italic,
        ToggleTask,
    ]
);

pub fn bindings() -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding as K;
    let c = Some("Editor");
    vec![
        K::new("backspace", Backspace, c),
        K::new("shift-backspace", Backspace, c),
        K::new("ctrl-backspace", DeleteWordLeft, c),
        K::new("delete", Delete, c),
        K::new("ctrl-delete", DeleteWordRight, c),
        K::new("left", Left, c),
        K::new("right", Right, c),
        K::new("up", Up, c),
        K::new("down", Down, c),
        K::new("ctrl-left", WordLeft, c),
        K::new("ctrl-right", WordRight, c),
        K::new("home", Home, c),
        K::new("end", End, c),
        K::new("ctrl-home", DocStart, c),
        K::new("ctrl-end", DocEnd, c),
        K::new("pageup", PageUp, c),
        K::new("pagedown", PageDown, c),
        K::new("shift-left", SelectLeft, c),
        K::new("shift-right", SelectRight, c),
        K::new("shift-up", SelectUp, c),
        K::new("shift-down", SelectDown, c),
        K::new("ctrl-shift-left", SelectWordLeft, c),
        K::new("ctrl-shift-right", SelectWordRight, c),
        K::new("shift-home", SelectHome, c),
        K::new("shift-end", SelectEnd, c),
        K::new("ctrl-shift-home", SelectDocStart, c),
        K::new("ctrl-shift-end", SelectDocEnd, c),
        K::new("ctrl-a", SelectAll, c),
        K::new("enter", Newline, c),
        K::new("shift-enter", Newline, c),
        K::new("tab", Tab, c),
        K::new("shift-tab", Outdent, c),
        K::new("ctrl-z", Undo, c),
        K::new("ctrl-shift-z", Redo, c),
        K::new("ctrl-y", Redo, c),
        K::new("ctrl-c", Copy, c),
        K::new("ctrl-insert", Copy, c),
        K::new("ctrl-x", Cut, c),
        K::new("shift-delete", Cut, c),
        K::new("ctrl-v", Paste, c),
        K::new("shift-insert", Paste, c),
        K::new("ctrl-shift-up", MoveLineUp, c),
        K::new("ctrl-shift-down", MoveLineDown, c),
        K::new("alt-shift-up", DuplicateLineUp, c),
        K::new("alt-shift-down", DuplicateLineDown, c),
        K::new("ctrl-l", SelectLine, c),
        K::new("ctrl-b", Bold, c),
        K::new("ctrl-i", Italic, c),
        K::new("ctrl-enter", ToggleTask, c),
    ]
}

pub enum EditorEvent {
    Changed,
}

struct LaidLine {
    src: Range<usize>,
    view: LineView,
    wrapped: WrappedLine,
    /// Top, relative to the content origin.
    top: Pixels,
    height: Pixels,
    line_height: Pixels,
    /// Text x offset relative to the content's left edge.
    x: Pixels,
}

const CHECKBOX_SIZE: f32 = 16.;
/// Space between the checkbox and the task text.
const CHECKBOX_GAP: f32 = 8.;

impl LaidLine {
    /// Checkbox bounds relative to the content origin, if one is painted.
    fn checkbox(&self) -> Option<Bounds<Pixels>> {
        let at = self.view.checkbox_at?;
        let lh = self.line_height;
        let start = self.wrapped.position_for_index(at, lh)?.x;
        let text = self.wrapped.position_for_index(at + TASK_PAD.len(), lh)?.x;
        let d = px(CHECKBOX_SIZE);
        let x = (text - px(CHECKBOX_GAP) - d).max(start);
        Some(Bounds::new(
            point(self.x + x, self.top + (lh - d) / 2.),
            size(d, d),
        ))
    }
}

struct Layout {
    bounds: Bounds<Pixels>,
    /// Where content y=0 is painted (includes scroll offset).
    origin: Point<Pixels>,
    lines: Vec<LaidLine>,
    content_height: Pixels,
    text_width: Pixels,
    peek: Option<PeekLayout>,
}

/// The neighbouring note, laid out read-only beside the current one.
struct PeekLayout {
    origin: Point<Pixels>,
    lines: Vec<LaidLine>,
    empty: bool,
}

/// A neighbouring note shown during a swipe; `side` +1 = right, -1 = left.
struct Peek {
    text: String,
    side: f32,
}

/// Space between the current note and the one peeking in.
const PAGE_GAP: f32 = 24.;

pub struct Editor {
    pub buffer: Buffer,
    focus_handle: FocusHandle,
    pub read_only: bool,
    marked_range: Option<Range<usize>>,
    layout: Option<Layout>,
    scroll_y: Pixels,
    scroll_to_cursor: bool,
    is_selecting: bool,
    /// Dragging the scrollbar thumb: where in the thumb it was grabbed.
    scroll_grab: Option<Pixels>,
    /// Pointer over the scrollbar (it widens and darkens).
    scrollbar_hover: bool,
    reported_version: u64,
    /// Horizontal offset while a swipe is dragging the note.
    drag_x: f32,
    /// Offset animation towards rest (note switch or swipe snap-back).
    anim: Option<OffsetAnim>,
    /// Neighbouring note shown beside this one while swiping.
    peek: Option<Peek>,
    /// Editor width at the last layout (swipe geometry).
    width: f32,
    /// The last whole-line copy, to paste it as a line.
    line_clipboard: Option<String>,
    pub placeholder: &'static str,
    /// Caret blink phase; reset to visible on every caret move or edit.
    caret_visible: bool,
    _blink: Option<gpui::Task<()>>,
}

/// Half a blink period (time the caret stays on, then off).
const BLINK: Duration = Duration::from_millis(530);

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Animates the note's horizontal offset (and opacity) back to rest.
#[derive(Clone, Copy)]
struct OffsetAnim {
    start: Instant,
    duration: Duration,
    from_x: f32,
    from_alpha: f32,
}

impl OffsetAnim {
    fn new(from_x: f32, from_alpha: f32) -> Self {
        // longer trips take a bit longer, so they stay readable
        let ms = 160.0 + from_x.abs().min(240.0) * 0.6;
        Self {
            start: Instant::now(),
            duration: Duration::from_secs_f32(ms / 1000.0),
            from_x,
            from_alpha,
        }
    }

    /// (offset, alpha, finished)
    fn at(&self) -> (f32, f32, bool) {
        let t = (self.start.elapsed().as_secs_f32() / self.duration.as_secs_f32()).min(1.0);
        let e = ease_out(t);
        (
            self.from_x * (1.0 - e),
            self.from_alpha + (1.0 - self.from_alpha) * e,
            t >= 1.0,
        )
    }
}

/// Opacity of a page `dx` pixels away from rest, in an editor `w` wide.
fn pos_alpha(dx: f32, w: f32) -> f32 {
    1.0 - 0.35 * (dx.abs() / w.max(1.0)).min(1.0)
}

impl Editor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            buffer: Buffer::default(),
            focus_handle: cx.focus_handle(),
            read_only: false,
            marked_range: None,
            layout: None,
            scroll_y: px(0.),
            scroll_to_cursor: false,
            is_selecting: false,
            scroll_grab: None,
            scrollbar_hover: false,
            reported_version: 0,
            drag_x: 0.,
            anim: None,
            peek: None,
            width: theme::WINDOW_W,
            line_clipboard: None,
            placeholder: "Start typing…",
            caret_visible: true,
            _blink: None,
        }
    }

    /// Shows the caret and restarts its blink cycle (called whenever the
    /// caret moves or the text changes, so it never blinks while typing).
    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self._blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let alive = this.update(cx, |e, cx| {
                    e.caret_visible = !e.caret_visible;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    /// Loads another note's text (no history, caret at the end). With
    /// `slide_from` the note slides in from that horizontal offset (px).
    pub fn load(
        &mut self,
        text: String,
        read_only: bool,
        slide_from: Option<f32>,
        cx: &mut Context<Self>,
    ) {
        let end = text.len();
        self.buffer = Buffer::new(text);
        self.buffer.sel = Selection::caret(end);
        self.reported_version = self.buffer.version;
        self.read_only = read_only;
        self.scroll_y = px(0.);
        self.scroll_to_cursor = true;
        self.marked_range = None;
        self.drag_x = 0.;
        self.peek = None;
        self.anim = slide_from.map(|x| OffsetAnim::new(x, 0.35));
        self.restart_blink(cx);
        cx.notify();
    }

    /// Width of one page (the editor), for swipe distances.
    pub fn page_width(&self) -> f32 {
        self.width
    }

    /// Current horizontal drag offset.
    pub fn drag_x(&self) -> f32 {
        self.drag_x
    }

    /// Moves the note with a swipe in progress; `peek` is the text of the
    /// note coming in from the other side (None: nothing there).
    pub fn set_drag(&mut self, dx: f32, peek: Option<String>, cx: &mut Context<Self>) {
        self.drag_x = dx;
        self.anim = None;
        self.peek = peek.map(|text| Peek {
            text,
            side: if dx < 0. { 1. } else { -1. },
        });
        cx.notify();
    }

    /// Swipe released without switching: the note springs back.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag_x != 0. {
            self.anim = Some(OffsetAnim::new(self.drag_x, 1.0));
            self.drag_x = 0.;
        } else {
            self.peek = None;
        }
        cx.notify();
    }

    /// After a swipe switched note: this (new) note slides in from `from_x`
    /// while the previous one, `old_text`, slides out beside it.
    pub fn swipe_in(&mut self, from_x: f32, old_text: String, cx: &mut Context<Self>) {
        self.anim = Some(OffsetAnim::new(from_x, 1.0));
        self.peek = Some(Peek {
            text: old_text,
            side: -from_x.signum(),
        });
        cx.notify();
    }

    /// Applies a remote change to the open note, keeping the caret.
    pub fn replace_from_remote(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.buffer.text() {
            return;
        }
        self.buffer.reset_text(text);
        self.reported_version = self.buffer.version;
        self.marked_range = None;
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.scroll_to_cursor = true;
        self.restart_blink(cx);
        if self.buffer.version != self.reported_version {
            self.reported_version = self.buffer.version;
            cx.emit(EditorEvent::Changed);
        }
        cx.notify();
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        self.scroll_to_cursor = true;
        self.restart_blink(cx);
        cx.notify();
    }

    fn editable(&self) -> bool {
        !self.read_only
    }

    // ----- movement ---------------------------------------------------------

    fn horizontal(&mut self, dir: i32, word: bool, extend: bool, cx: &mut Context<Self>) {
        let b = &mut self.buffer;
        let r = b.sel.range();
        let target = if !extend && !b.sel.is_empty() && !word {
            if dir < 0 { r.start } else { r.end }
        } else if dir < 0 {
            if word {
                b.prev_word(b.cursor())
            } else {
                b.prev_grapheme(b.cursor())
            }
        } else if word {
            b.next_word(b.cursor())
        } else {
            b.next_grapheme(b.cursor())
        };
        b.goal_x = None;
        b.move_to(target, extend);
        self.moved(cx);
    }

    fn vertical(&mut self, dir: i32, extend: bool, cx: &mut Context<Self>) {
        let target =
            self.vertical_target(dir)
                .unwrap_or(if dir < 0 { 0 } else { self.buffer.len() });
        self.buffer.move_to(target, extend);
        self.moved(cx);
    }

    /// Offset one visual row above/below the caret, keeping the goal x.
    fn vertical_target(&mut self, dir: i32) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let (pos, lh) = self.caret_position(layout)?;
        let goal = *self.buffer.goal_x.get_or_insert(f32::from(pos.x));
        let mut y = if dir < 0 {
            pos.y - px(1.)
        } else {
            pos.y + lh + px(1.)
        };
        // headings have a gap above them: step over it, one row at a time
        if let Some(i) = layout.lines.iter().position(|l| y < l.top + l.height)
            && y < layout.lines[i].top
        {
            y = if dir > 0 || i == 0 {
                layout.lines[i].top
            } else {
                let prev = &layout.lines[i - 1];
                prev.top + prev.height - px(1.)
            };
        }
        if y < px(0.) {
            return Some(0);
        }
        if y > layout.content_height {
            return Some(self.buffer.len());
        }
        let p = point(layout.origin.x + px(goal), layout.origin.y + y);
        let o = self.offset_for_point(p);
        self.buffer.goal_x = Some(goal);
        o
    }

    fn page(&mut self, dir: i32, cx: &mut Context<Self>) {
        let Some(layout) = self.layout.as_ref() else {
            return;
        };
        let h = layout.bounds.size.height;
        if let Some((pos, _)) = self.caret_position(layout) {
            let y = pos.y + h * dir as f32 * 0.85;
            let p = point(
                layout.origin.x + pos.x,
                layout.origin.y + y.max(px(0.)).min(layout.content_height),
            );
            if let Some(o) = self.offset_for_point(p) {
                self.buffer.move_to(o, false);
            }
        }
        self.moved(cx);
    }

    fn home(&mut self, extend: bool, cx: &mut Context<Self>) {
        let b = &mut self.buffer;
        let ls = b.line_start(b.cursor());
        let line = &b.text()[ls..b.line_end(b.cursor())];
        let first = ls + (line.len() - line.trim_start().len());
        let target = if b.cursor() == first { ls } else { first };
        b.goal_x = None;
        b.move_to(target, extend);
        self.moved(cx);
    }

    fn end(&mut self, extend: bool, cx: &mut Context<Self>) {
        let b = &mut self.buffer;
        let t = b.line_end(b.cursor());
        b.goal_x = None;
        b.move_to(t, extend);
        self.moved(cx);
    }

    // ----- geometry ---------------------------------------------------------

    /// Caret position relative to the content origin + its line height.
    fn caret_position(&self, layout: &Layout) -> Option<(Point<Pixels>, Pixels)> {
        let c = self.buffer.cursor();
        let line = layout
            .lines
            .iter()
            .find(|l| c >= l.src.start && c <= l.src.end)?;
        let local = line.view.source_to_display(c - line.src.start);
        let p = line
            .wrapped
            .position_for_index(local, line.line_height)
            .unwrap_or(point(px(0.), px(0.)));
        Some((point(line.x + p.x, line.top + p.y), line.line_height))
    }

    fn line_at_y(layout: &Layout, y: Pixels) -> Option<&LaidLine> {
        let first = layout.lines.first()?;
        if y < first.top {
            return Some(first);
        }
        // a gap above a line (headings) belongs to that line
        layout
            .lines
            .iter()
            .find(|l| y < l.top + l.height)
            .or(layout.lines.last())
    }

    /// Buffer offset under a window-space point.
    fn offset_for_point(&self, p: Point<Pixels>) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let local = p - layout.origin;
        if local.y < px(0.) {
            return Some(0);
        }
        if local.y >= layout.content_height {
            return Some(self.buffer.len());
        }
        let line = Self::line_at_y(layout, local.y)?;
        let lp = point(
            local.x - line.x,
            (local.y - line.top).max(px(0.)).min(line.height - px(1.)),
        );
        let d = match line
            .wrapped
            .closest_index_for_position(lp, line.line_height)
        {
            Ok(i) | Err(i) => i,
        };
        Some(line.src.start + line.view.display_to_source(d).min(line.src.len()))
    }

    /// Hit-tests painted checkboxes and links on rendered lines.
    fn decoration_at(&self, p: Point<Pixels>) -> Option<Decoration> {
        let layout = self.layout.as_ref()?;
        let local = p - layout.origin;
        let line = Self::line_at_y(layout, local.y)?;
        if local.y < line.top || local.y > line.top + line.height {
            return None;
        }
        if let Some(b) = line.checkbox() {
            let slop = px(4.);
            if local.x >= b.left() - slop
                && local.x <= b.right() + slop
                && local.y < line.top + line.line_height
            {
                return Some(Decoration::Checkbox(line.src.start));
            }
        }
        let lp = point(local.x - line.x, local.y - line.top);
        if let Ok(d) = line.wrapped.index_for_position(lp, line.line_height) {
            for (r, url) in &line.view.links {
                if r.contains(&d) {
                    return Some(Decoration::Link(url.clone()));
                }
            }
        }
        None
    }

    /// The scrollbar, if the note scrolls: hit area, thumb, max scroll.
    fn scrollbar(&self) -> Option<Scrollbar> {
        let l = self.layout.as_ref()?;
        Scrollbar::new(l.bounds, l.content_height, self.scroll_y)
    }

    /// Scrolls so the thumb, grabbed `grab` below its top, is under `y`.
    fn drag_scrollbar(&mut self, y: Pixels, grab: Pixels, cx: &mut Context<Self>) {
        let Some(sb) = self.scrollbar() else {
            return;
        };
        let room = sb.track.size.height - sb.thumb.size.height;
        if room > px(0.) {
            let t = ((y - grab - sb.track.top()) / room).clamp(0., 1.);
            self.scroll_y = sb.max_scroll * t;
            cx.notify();
        }
    }

    // ----- mouse ------------------------------------------------------------

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        if let Some(sb) = self.scrollbar()
            && sb.hit.contains(&ev.position)
        {
            // on the thumb: drag it from where it was grabbed; on the
            // track: jump there (thumb centred) and keep dragging
            let grab = if sb.thumb.top() <= ev.position.y && ev.position.y <= sb.thumb.bottom() {
                ev.position.y - sb.thumb.top()
            } else {
                sb.thumb.size.height / 2.
            };
            self.scroll_grab = Some(grab);
            self.drag_scrollbar(ev.position.y, grab, cx);
            return;
        }
        if !ev.modifiers.shift {
            match self.decoration_at(ev.position) {
                Some(Decoration::Checkbox(o)) if self.editable() => {
                    self.buffer.toggle_task_at(o);
                    self.changed(cx);
                    return;
                }
                Some(Decoration::Link(url)) if ev.modifiers.control || self.read_only => {
                    let _ = open::that_detached(url);
                    return;
                }
                _ => {}
            }
        }
        let Some(o) = self.offset_for_point(ev.position) else {
            return;
        };
        self.buffer.goal_x = None;
        match ev.click_count {
            2 => {
                let s = self
                    .buffer
                    .prev_word(self.buffer.next_grapheme(o).min(self.buffer.len()));
                let e = self.buffer.next_word(s);
                self.buffer.sel = Selection { anchor: s, head: e };
            }
            3 => {
                self.buffer.move_to(o, false);
                self.buffer.select_line();
            }
            _ => {
                self.is_selecting = true;
                self.buffer.move_to(o, ev.modifiers.shift);
            }
        }
        self.restart_blink(cx);
        cx.notify();
    }

    /// Extends a mouse selection. Registered on the window (see `paint`),
    /// so it keeps following the pointer outside the editor and, as the
    /// OS captures the mouse during a drag, outside the window too.
    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(grab) = self.scroll_grab {
            if ev.pressed_button == Some(MouseButton::Left) {
                self.drag_scrollbar(ev.position.y, grab, cx);
            } else {
                self.scroll_grab = None;
                cx.notify();
            }
            return;
        }
        let hover = self.scrollbar().is_some_and(|sb| sb.hit.contains(&ev.position));
        if hover != self.scrollbar_hover {
            self.scrollbar_hover = hover;
            cx.notify();
        }
        if !self.is_selecting {
            return;
        }
        if ev.pressed_button != Some(MouseButton::Left) {
            // released where we couldn't hear it
            self.is_selecting = false;
            return;
        }
        if let Some(o) = self.offset_for_point(ev.position)
            && o != self.buffer.sel.head
        {
            self.buffer.sel.head = o;
            self.scroll_to_cursor = true;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = false;
        if self.scroll_grab.take().is_some() {
            cx.notify();
        }
    }

    fn on_scroll(&mut self, ev: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = match ev.delta {
            ScrollDelta::Pixels(p) => p,
            ScrollDelta::Lines(l) => point(px(l.x * 40.), px(l.y * 40.)),
        };
        // horizontal gestures are for switching notes (handled by the app)
        if delta.y.abs() <= delta.x.abs() || ev.modifiers.control {
            return;
        }
        self.scroll_y -= delta.y;
        self.clamp_scroll();
        cx.notify();
    }

    fn clamp_scroll(&mut self) {
        let max = match &self.layout {
            Some(l) => max_scroll(l.content_height, l.bounds.size.height),
            None => px(0.),
        };
        self.scroll_y = self.scroll_y.max(px(0.)).min(max);
    }

    // ----- actions ----------------------------------------------------------

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            // Backspace right after a list marker removes the marker.
            self.buffer.backspace(false);
            self.changed(cx);
        }
    }
    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.backspace(true);
            self.changed(cx);
        }
    }
    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.delete_forward(false);
            self.changed(cx);
        }
    }
    fn delete_word_right(&mut self, _: &DeleteWordRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.delete_forward(true);
            self.changed(cx);
        }
    }
    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(-1, false, false, cx)
    }
    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(1, false, false, cx)
    }
    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(-1, true, false, cx)
    }
    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(1, true, false, cx)
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(-1, false, true, cx)
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(1, false, true, cx)
    }
    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(-1, true, true, cx)
    }
    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.horizontal(1, true, true, cx)
    }
    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if !self.buffer.sel.is_empty() {
            let s = self.buffer.sel.range().start;
            self.buffer.move_to(s, false);
        }
        self.vertical(-1, false, cx)
    }
    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if !self.buffer.sel.is_empty() {
            let e = self.buffer.sel.range().end;
            self.buffer.move_to(e, false);
        }
        self.vertical(1, false, cx)
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1, true, cx)
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1, true, cx)
    }
    fn home_action(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.home(false, cx)
    }
    fn end_action(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.end(false, cx)
    }
    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.home(true, cx)
    }
    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.end(true, cx)
    }
    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_to(0, false);
        self.moved(cx)
    }
    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        let l = self.buffer.len();
        self.buffer.move_to(l, false);
        self.moved(cx)
    }
    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_to(0, true);
        self.moved(cx)
    }
    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        let l = self.buffer.len();
        self.buffer.move_to(l, true);
        self.moved(cx)
    }
    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.page(-1, cx)
    }
    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.page(1, cx)
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_all();
        self.restart_blink(cx);
        cx.notify()
    }
    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.newline();
            self.changed(cx)
        }
    }
    fn tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.indent(false);
            self.changed(cx)
        }
    }
    fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.indent(true);
            self.changed(cx)
        }
    }
    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() && self.buffer.undo() {
            self.changed(cx)
        }
    }
    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() && self.buffer.redo() {
            self.changed(cx)
        }
    }
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = if self.buffer.sel.is_empty() {
            let (_, line) = self.buffer.current_line_with_newline();
            self.line_clipboard = Some(line.clone());
            line
        } else {
            self.line_clipboard = None;
            self.buffer.text()[self.buffer.sel.range()].to_string()
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.buffer.sel.is_empty() {
            let (range, line) = self.buffer.current_line_with_newline();
            self.line_clipboard = Some(line.clone());
            cx.write_to_clipboard(ClipboardItem::new_string(line));
            self.buffer.edit(range, "", EditKind::Other);
        } else {
            self.line_clipboard = None;
            let r = self.buffer.sel.range();
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.buffer.text()[r.clone()].to_string(),
            ));
            self.buffer.edit(r, "", EditKind::Other);
        }
        self.changed(cx)
    }
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) else {
            return;
        };
        let text = text.replace("\r\n", "\n");
        if self.buffer.sel.is_empty() && self.line_clipboard.as_deref() == Some(text.as_str()) {
            // whole-line paste goes above the current line, like IDEs
            let ls = self.buffer.line_start(self.buffer.cursor());
            let caret = self.buffer.cursor() + text.len();
            self.buffer.edit(ls..ls, &text, EditKind::Other);
            self.buffer.sel = Selection::caret(caret);
        } else {
            self.buffer
                .edit(self.buffer.sel.range(), &text, EditKind::Other);
        }
        self.changed(cx)
    }
    fn move_line_up(&mut self, _: &MoveLineUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.move_lines(true);
            self.changed(cx)
        }
    }
    fn move_line_down(&mut self, _: &MoveLineDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.move_lines(false);
            self.changed(cx)
        }
    }
    fn duplicate_up(&mut self, _: &DuplicateLineUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.duplicate_lines(true);
            self.changed(cx)
        }
    }
    fn duplicate_down(&mut self, _: &DuplicateLineDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.duplicate_lines(false);
            self.changed(cx)
        }
    }
    fn select_line(&mut self, _: &SelectLine, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_line();
        self.moved(cx)
    }
    fn bold(&mut self, _: &Bold, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.toggle_wrap("*");
            self.changed(cx)
        }
    }
    fn italic(&mut self, _: &Italic, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            self.buffer.toggle_wrap("_");
            self.changed(cx)
        }
    }
    fn toggle_task(&mut self, _: &ToggleTask, _: &mut Window, cx: &mut Context<Self>) {
        if self.editable() {
            let c = self.buffer.cursor();
            if !self.buffer.toggle_task_at(c) {
                // turn the line into a task
                let ls = self.buffer.line_start(c);
                let sel = self.buffer.sel;
                self.buffer.edit(ls..ls, "[] ", EditKind::Other);
                self.buffer.sel = Selection {
                    anchor: sel.anchor + 3,
                    head: sel.head + 3,
                };
            }
            self.changed(cx)
        }
    }

    // ----- utf16 helpers (IME) ----------------------------------------------

    fn offset_from_utf16(&self, o: usize) -> usize {
        let mut u8o = 0;
        let mut u16o = 0;
        for ch in self.buffer.text().chars() {
            if u16o >= o {
                break;
            }
            u16o += ch.len_utf16();
            u8o += ch.len_utf8();
        }
        u8o
    }

    fn offset_to_utf16(&self, o: usize) -> usize {
        let mut u16o = 0;
        let mut u8o = 0;
        for ch in self.buffer.text().chars() {
            if u8o >= o {
                break;
            }
            u8o += ch.len_utf8();
            u16o += ch.len_utf16();
        }
        u16o
    }

    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end)
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }
}

enum Decoration {
    Checkbox(usize),
    Link(String),
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.range_from_utf16(&range_utf16);
        actual.replace(self.range_to_utf16(&r));
        Some(self.buffer.text()[r].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.buffer.sel.range()),
            reversed: self.buffer.sel.reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.buffer.sel.range());
        self.buffer.sel = Selection {
            anchor: range.start,
            head: range.end,
        };
        self.buffer.insert(text);
        self.marked_range = None;
        self.changed(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        new_sel_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.buffer.sel.range());
        self.buffer.edit(range.clone(), text, EditKind::Insert);
        self.marked_range = (!text.is_empty()).then(|| range.start..range.start + text.len());
        if let Some(sel) = new_sel_utf16 {
            // relative to the marked text
            let mut acc16 = 0;
            let mut s = None;
            let mut e = None;
            for (i, ch) in text.char_indices() {
                if acc16 == sel.start && s.is_none() {
                    s = Some(i);
                }
                if acc16 == sel.end && e.is_none() {
                    e = Some(i);
                }
                acc16 += ch.len_utf16();
            }
            let s = s.unwrap_or(text.len());
            let e = e.unwrap_or(text.len());
            self.buffer.sel = Selection {
                anchor: range.start + s,
                head: range.start + e,
            };
        }
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        _bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let (p, lh) = self.caret_position(layout)?;
        Some(Bounds::new(layout.origin + p, size(px(2.), lh)))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let o = self.offset_for_point(p)?;
        Some(self.offset_to_utf16(o))
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("editor")
            .key_context("Editor")
            .track_focus(&self.focus_handle)
            .size_full()
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::home_action))
            .on_action(cx.listener(Self::end_action))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::move_line_up))
            .on_action(cx.listener(Self::move_line_down))
            .on_action(cx.listener(Self::duplicate_up))
            .on_action(cx.listener(Self::duplicate_down))
            .on_action(cx.listener(Self::select_line))
            .on_action(cx.listener(Self::bold))
            .on_action(cx.listener(Self::italic))
            .on_action(cx.listener(Self::toggle_task))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(EditorElement {
                editor: cx.entity(),
            })
    }
}

// ---------------------------------------------------------------------------
// Element

struct EditorElement {
    editor: Entity<Editor>,
}

impl IntoElement for EditorElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

/// Scrollbar geometry, in window coordinates.
struct Scrollbar {
    /// Where a press grabs the scrollbar: wider than the thumb, but clear
    /// of the window's resize edge (5 px, Windows) on the right.
    hit: Bounds<Pixels>,
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    max_scroll: Pixels,
}

/// Thumb right edge, from the window's right edge.
const SCROLLBAR_RIGHT: f32 = 7.;
const SCROLLBAR_HIT_W: f32 = 16.;

impl Scrollbar {
    fn new(bounds: Bounds<Pixels>, text_h: Pixels, scroll_y: Pixels) -> Option<Self> {
        let view_h = bounds.size.height;
        let max_scroll = max_scroll(text_h, view_h);
        if max_scroll <= px(1.) {
            return None;
        }
        // keep the thumb clear of the rounded window corners
        let inset = px(theme::WINDOW_RADIUS);
        let right = bounds.right() - px(SCROLLBAR_RIGHT);
        let track = Bounds::new(
            point(right - px(8.), bounds.top() + inset),
            size(px(8.), view_h - inset * 2.),
        );
        let thumb_h = (track.size.height * (view_h / (max_scroll + view_h))).max(px(32.));
        let t = (scroll_y / max_scroll).clamp(0., 1.);
        let thumb = Bounds::new(
            point(track.left(), track.top() + (track.size.height - thumb_h) * t),
            size(track.size.width, thumb_h),
        );
        let hit = Bounds::new(
            point(right + px(2.) - px(SCROLLBAR_HIT_W), bounds.top()),
            size(px(SCROLLBAR_HIT_W), view_h),
        );
        Some(Self {
            hit,
            track,
            thumb,
            max_scroll,
        })
    }
}

/// How far a note `text_h` tall can scroll in a view `view_h` tall. A note
/// that doesn't fit can scroll until its last line reaches the top third of
/// the view, so the end of the note isn't stuck at the bottom edge.
fn max_scroll(text_h: Pixels, view_h: Pixels) -> Pixels {
    let pad_top = px(theme::PAD_TOP);
    let total = pad_top + text_h + px(theme::PAD_BOTTOM);
    if total <= view_h {
        return px(0.);
    }
    (pad_top + text_h - view_h / 3.).max(total - view_h)
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn with_alpha(mut c: Hsla, a: f32) -> Hsla {
    c.a *= a;
    c
}

fn runs_for(view: &LineView, block: &Block, alpha: f32) -> Vec<TextRun> {
    view.spans
        .iter()
        .map(|(r, s): &(Range<usize>, Style)| {
            let code_block = matches!(block, Block::Code | Block::Fence);
            let mut f = font(if s.code || code_block {
                theme::MONO_FONT
            } else {
                theme::UI_FONT
            });
            if s.bold || matches!(block, Block::Heading(_)) {
                f.weight = if matches!(block, Block::Heading(_)) {
                    FontWeight::BOLD
                } else {
                    FontWeight::SEMIBOLD
                };
            }
            if s.italic {
                f.style = FontStyle::Italic;
            }
            let color = if s.marker {
                theme::marker()
            } else if s.link {
                theme::accent()
            } else if s.muted || matches!(block, Block::Quote) {
                theme::muted()
            } else {
                theme::ink()
            };
            TextRun {
                len: r.len(),
                font: f,
                color: with_alpha(color, alpha),
                background_color: (s.code && !code_block && !s.marker).then(theme::code_bg),
                underline: (s.link && !s.marker).then(|| UnderlineStyle {
                    thickness: px(1.),
                    color: Some(with_alpha(theme::accent(), 0.5 * alpha)),
                    wavy: false,
                }),
                strikethrough: s.strike.then(|| StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(theme::muted()),
                }),
            }
        })
        .collect()
}

/// Lays out every line of `text` (y from 0). `sel` is the selection when
/// focused; it decides which Markdown markers show. Returns the lines and
/// their total height.
fn lay_out(
    window: &mut Window,
    text: &str,
    sel: Option<Range<usize>>,
    text_width: Pixels,
    alpha: f32,
) -> (Vec<LaidLine>, Pixels) {
    let raw_lines: Vec<&str> = text.split('\n').collect();
    let code = code_state(&raw_lines);

    // the selection, relative to each line it touches
    let mut offsets = Vec::with_capacity(raw_lines.len());
    let mut at = 0;
    for l in &raw_lines {
        offsets.push(at..at + l.len());
        at += l.len() + 1;
    }
    let mut active: Vec<Option<Range<usize>>> = offsets
        .iter()
        .map(|r| {
            sel.as_ref()
                .filter(|sel| sel.start <= r.end && sel.end >= r.start)
                .map(|sel| sel.start.max(r.start) - r.start..sel.end.min(r.end) - r.start)
        })
        .collect();
    // a code block being edited shows its fences too
    let mut i = 0;
    while i < raw_lines.len() {
        if code[i] == Some(Block::Fence) {
            let start = i;
            let mut end = i + 1;
            while end < raw_lines.len() && code[end] == Some(Block::Code) {
                end += 1;
            }
            let end = end.min(raw_lines.len() - 1);
            if (start..=end).any(|k| active[k].is_some()) {
                for a in active.iter_mut().take(end + 1).skip(start) {
                    a.get_or_insert(0..0);
                }
            }
            i = end + 1;
        } else {
            i += 1;
        }
    }

    let mut lines = Vec::with_capacity(raw_lines.len());
    let mut y = px(0.);
    for (idx, line) in raw_lines.iter().enumerate() {
        let view = render_line(line, active[idx].clone(), code[idx].clone());
        let block = view.block.clone();
        let font_size = match block {
            Block::Heading(l) => theme::heading_size(l),
            Block::Code | Block::Fence => theme::FONT_SIZE - 1.5,
            _ => theme::FONT_SIZE,
        };
        let line_height = px((font_size * theme::LINE_HEIGHT).round());
        let x = if block == Block::Quote {
            px(14.)
        } else {
            px(0.)
        };
        let x = x + if matches!(block, Block::Code | Block::Fence) {
            px(8.)
        } else {
            px(0.)
        };
        let runs = runs_for(&view, &block, alpha);
        let wrapped = window
            .text_system()
            .shape_text(
                view.display.clone().into(),
                px(font_size),
                &runs,
                Some(text_width - x),
                None,
            )
            .ok()
            .and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)))
            .unwrap_or_default();
        let extra_top = match block {
            Block::Heading(1) if idx > 0 => px(8.),
            Block::Heading(_) if idx > 0 => px(4.),
            _ => px(0.),
        };
        y += extra_top;
        let height = wrapped.size(line_height).height.max(line_height);
        lines.push(LaidLine {
            src: offsets[idx].clone(),
            view,
            wrapped,
            top: y,
            height,
            line_height,
            x,
        });
        y += height;
    }
    (lines, y)
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    /// The scrollbar's hitbox (arrow cursor over it).
    type PrepaintState = Option<gpui::Hitbox>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = GStyle::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<gpui::Hitbox> {
        let focused = self.editor.read(cx).focus_handle.is_focused(window);
        let editor = self.editor.read(cx);
        let text = editor.buffer.text().to_string();
        let sel = editor.buffer.sel.range();
        let w = f32::from(bounds.size.width);
        let (dx, anim_alpha, anim_done) = match editor.anim {
            Some(a) => {
                let (x, alpha, done) = a.at();
                if !done {
                    window.request_animation_frame();
                }
                (x, alpha, done)
            }
            None => (editor.drag_x, 1.0, false),
        };
        let alpha = anim_alpha * pos_alpha(dx, w);
        let slide_dx = px(dx);
        let peek = editor.peek.as_ref().map(|p| (p.text.clone(), p.side));

        let text_width = (bounds.size.width - px(theme::PAD_X * 2.0)).max(px(40.));
        let (lines, y) = lay_out(
            window,
            &text,
            focused.then(|| sel.clone()),
            text_width,
            alpha,
        );
        let peek = peek.map(|(t, side)| {
            let x = dx + side * (w + PAGE_GAP);
            let (lines, _) = lay_out(window, &t, None, text_width, pos_alpha(x, w));
            PeekLayout {
                origin: point(
                    bounds.origin.x + px(theme::PAD_X + x),
                    bounds.origin.y + px(theme::PAD_TOP),
                ),
                lines,
                empty: t.is_empty(),
            }
        });

        self.editor.update(cx, |ed, _| {
            let view_h = bounds.size.height;
            let max_scroll = max_scroll(y, view_h);
            let mut layout = Layout {
                bounds,
                origin: point(
                    bounds.origin.x + px(theme::PAD_X) + slide_dx,
                    bounds.origin.y + px(theme::PAD_TOP),
                ),
                lines,
                content_height: y,
                text_width,
                peek,
            };
            if ed.scroll_to_cursor {
                ed.scroll_to_cursor = false;
                if let Some((p, lh)) = ed.caret_position(&layout) {
                    let top = p.y + px(theme::PAD_TOP);
                    let margin = px(24.);
                    if top - margin < ed.scroll_y {
                        ed.scroll_y = (top - margin - px(theme::PAD_TOP)).max(px(0.));
                    } else if top + lh + margin > ed.scroll_y + view_h {
                        ed.scroll_y = top + lh + margin - view_h;
                    }
                }
            }
            ed.scroll_y = ed.scroll_y.max(px(0.)).min(max_scroll);
            layout.origin.y -= ed.scroll_y;
            ed.layout = Some(layout);
            ed.width = w;
            if anim_done {
                ed.anim = None;
                ed.peek = None;
            }
        });
        let sb = self.editor.read(cx).scrollbar()?;
        Some(window.insert_hitbox(sb.hit, gpui::HitboxBehavior::Normal))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        scrollbar_hitbox: &mut Option<gpui::Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        let focused = focus.is_focused(window);

        // on the window, not the element: selections and scrollbar drags
        // keep following the pointer outside the editor and the window
        let editor = self.editor.downgrade();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                let _ = editor.update(cx, |e, cx| e.on_mouse_move(ev, cx));
            }
        });
        if let Some(hitbox) = scrollbar_hitbox {
            window.set_cursor_style(CursorStyle::Arrow, hitbox);
        }

        let Some(layout) = self.editor.update(cx, |e, _| e.layout.take()) else {
            return;
        };
        let editor = self.editor.read(cx);
        let sel = editor.buffer.sel.range();
        let caret = editor.buffer.cursor();
        let empty = editor.buffer.len() == 0;
        let placeholder = editor.placeholder;
        let scroll_y = editor.scroll_y;
        let read_only = editor.read_only;
        let scrollbar_active = editor.scrollbar_hover || editor.scroll_grab.is_some();
        let caret_visible = editor.caret_visible;
        let origin = layout.origin;

        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            paint_page(
                window,
                cx,
                &layout.lines,
                origin,
                bounds,
                layout.text_width,
                Some(&sel),
            );
            if let Some(peek) = &layout.peek {
                paint_page(
                    window,
                    cx,
                    &peek.lines,
                    peek.origin,
                    bounds,
                    layout.text_width,
                    None,
                );
                if peek.empty
                    && let Some(first) = peek.lines.first()
                {
                    paint_placeholder(window, cx, peek.origin, first, placeholder);
                }
            }
            if empty
                && !read_only
                && let Some(first) = layout.lines.first()
            {
                paint_placeholder(window, cx, origin, first, placeholder);
            }

            // caret
            if focused
                && caret_visible
                && sel.is_empty()
                && !read_only
                && let Some(line) = layout
                    .lines
                    .iter()
                    .find(|l| caret >= l.src.start && caret <= l.src.end)
            {
                let d = line.view.source_to_display(caret - line.src.start);
                if let Some(p) = line.wrapped.position_for_index(d, line.line_height) {
                    let h = line.line_height * 0.8;
                    window.paint_quad(fill(
                        Bounds::new(
                            point(
                                origin.x + line.x + p.x - px(0.5),
                                origin.y + line.top + p.y + (line.line_height - h) / 2.,
                            ),
                            size(px(1.5), h),
                        ),
                        theme::accent(),
                    ));
                }
            }

            if let Some(sb) = Scrollbar::new(bounds, layout.content_height, scroll_y) {
                let active = scrollbar_active;
                let w = if active { px(8.) } else { px(6.) };
                let thumb = Bounds::new(
                    point(sb.thumb.right() - w, sb.thumb.top()),
                    size(w, sb.thumb.size.height),
                );
                let color = if active {
                    theme::scrollbar_active()
                } else {
                    theme::scrollbar()
                };
                window.paint_quad(fill(thumb, color).corner_radii(w / 2.));
            }
        });
        self.editor.update(cx, |e, _| e.layout = Some(layout));
    }
}

/// Paints one page of laid-out lines (block backgrounds, selection, text,
/// bullets and checkboxes) with content y=0 at `origin`.
fn paint_page(
    window: &mut Window,
    cx: &mut App,
    lines: &[LaidLine],
    origin: Point<Pixels>,
    bounds: Bounds<Pixels>,
    text_width: Pixels,
    sel: Option<&Range<usize>>,
) {
    let full_left = origin.x - px(8.);
    let full_width = text_width + px(16.);
    for line in lines {
        let top = origin.y + line.top;
        if top > bounds.bottom() || top + line.height < bounds.top() {
            continue;
        }
        // block backgrounds
        match line.view.block {
            Block::Code | Block::Fence => window.paint_quad(fill(
                Bounds::new(point(full_left, top), size(full_width, line.height)),
                theme::code_bg(),
            )),
            Block::Quote => window.paint_quad(
                fill(
                    Bounds::new(
                        point(origin.x + px(2.), top + px(2.)),
                        size(px(3.), line.height - px(4.)),
                    ),
                    theme::border(),
                )
                .corner_radii(px(1.5)),
            ),
            // drawn only while its dashes are hidden
            Block::Rule if line.view.display.is_empty() => window.paint_quad(fill(
                Bounds::new(
                    point(origin.x, top + (line.line_height / 2.).round()),
                    size(text_width, px(1.)),
                ),
                theme::border(),
            )),
            _ => {}
        }

        // selection
        if let Some(sel) = sel
            && !sel.is_empty()
            && sel.start <= line.src.end
            && sel.end >= line.src.start
        {
            let s = sel.start.max(line.src.start) - line.src.start;
            let e = sel.end.min(line.src.end) - line.src.start;
            let (s, e) = (
                line.view.source_to_display(s),
                line.view.source_to_display(e),
            );
            let lh = line.line_height;
            if let (Some(p0), Some(p1)) = (
                line.wrapped.position_for_index(s, lh),
                line.wrapped.position_for_index(e, lh),
            ) {
                let row0 = (p0.y / lh) as usize;
                let row1 = (p1.y / lh) as usize;
                let newline_extra = if sel.end > line.src.end {
                    px(6.)
                } else {
                    px(0.)
                };
                for row in row0..=row1 {
                    let x0 = if row == row0 { p0.x } else { px(0.) };
                    let x1 = if row == row1 {
                        p1.x + newline_extra
                    } else {
                        text_width - line.x
                    };
                    if x1 > x0 {
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(origin.x + line.x + x0, top + lh * row as f32),
                                    size(x1 - x0, lh),
                                ),
                                theme::selection(),
                            )
                            .corner_radii(px(2.)),
                        );
                    }
                }
            }
        }

        // text
        let _ = line.wrapped.paint(
            point(origin.x + line.x, top),
            line.line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        );

        // bullets & checkboxes whose syntax is hidden
        {
            let lh = line.line_height;
            if let Some(at) = line.view.bullet_at
                && let Some(p) = line.wrapped.position_for_index(at, lh)
            {
                let d = px(5.);
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(origin.x + line.x + p.x + px(3.), top + (lh - d) / 2.),
                            size(d, d),
                        ),
                        theme::muted(),
                    )
                    .corner_radii(d / 2.),
                );
            }
            if let Some(b) = line.checkbox() {
                let b = Bounds::new(origin + b.origin, b.size);
                let checked = matches!(line.view.block, Block::Task(true));
                if checked {
                    window.paint_quad(fill(b, theme::accent()).corner_radii(px(4.)));
                    paint_check(window, b);
                } else {
                    window.paint_quad(quad(
                        b,
                        px(4.),
                        gpui::transparent_black(),
                        px(1.5),
                        theme::marker(),
                        Default::default(),
                    ));
                }
            }
        }
    }
}

/// The muted placeholder shown on an empty note.
fn paint_placeholder(
    window: &mut Window,
    cx: &mut App,
    origin: Point<Pixels>,
    first: &LaidLine,
    placeholder: &'static str,
) {
    let run = TextRun {
        len: placeholder.len(),
        font: font(theme::UI_FONT),
        color: theme::marker(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let l = window
        .text_system()
        .shape_line(placeholder.into(), px(theme::FONT_SIZE), &[run], None);
    let _ = l.paint(
        point(origin.x, origin.y + first.top),
        first.line_height,
        window,
        cx,
    );
}

/// A white stroked tick inside a checked checkbox.
fn paint_check(window: &mut Window, b: Bounds<Pixels>) {
    let o = b.origin;
    let s = f32::from(b.size.width);
    let w = px(s * 0.125);
    let p = |x: f32, y: f32| point(o.x + px(x * s), o.y + px(y * s));
    let pts = [p(0.27, 0.52), p(0.43, 0.68), p(0.74, 0.35)];
    let mut path = gpui::PathBuilder::stroke(w);
    path.move_to(pts[0]);
    path.line_to(pts[1]);
    path.line_to(pts[2]);
    if let Ok(path) = path.build() {
        window.paint_path(path, gpui::white());
    }
    // round the ends and the corner, like a line icon
    for c in pts {
        window.paint_quad(
            fill(
                Bounds::new(c - point(w / 2., w / 2.), size(w, w)),
                gpui::white(),
            )
            .corner_radii(w / 2.),
        );
    }
}
