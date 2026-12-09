//! The shortcuts panel shown in the dashboard (overview). Keep these
//! tables in sync with `app::bindings` and `editor::view::bindings`.

use crate::theme;
use gpui::{FontWeight, IntoElement, ParentElement, Styled, div, px};

/// (keys, what they do)
type Shortcut = (&'static str, &'static str);

/// Moving around the app.
const APP: &[Shortcut] = &[
    ("Ctrl+D  ·  Ctrl+O", "Open / close the dashboard"),
    ("Esc", "Back to the note"),
    ("Ctrl+N", "New note"),
    ("Ctrl+Alt+←  /  →", "Previous / next note"),
    ("Ctrl+PgUp  /  PgDn", "Previous / next note"),
    ("Wheel-click + drag", "Swipe to the previous / next note"),
    ("Two-finger swipe", "Swipe to the previous / next note"),
    ("Ctrl+scroll", "Zoom out to the dashboard / into a note"),
    ("Ctrl+Shift+Backspace", "Delete the note"),
];

/// Writing in a note.
const EDITOR: &[Shortcut] = &[
    ("Ctrl+B  /  Ctrl+I", "Bold / italic"),
    ("Ctrl+Enter", "Toggle a task checkbox"),
    ("Ctrl+click", "Open a link"),
    ("Ctrl+Z", "Undo"),
    ("Ctrl+Shift+Z  ·  Ctrl+Y", "Redo"),
    ("Ctrl+C  /  X  /  V", "Copy / cut / paste (whole line if nothing is selected)"),
    ("Ctrl+A", "Select all"),
    ("Ctrl+L", "Select the line (repeat to extend)"),
    ("Ctrl+Shift+↑  /  ↓", "Move lines up / down"),
    ("Alt+Shift+↑  /  ↓", "Duplicate lines up / down"),
    ("Tab  /  Shift+Tab", "Indent / outdent"),
    ("Ctrl+←  /  →", "Previous / next word"),
    ("Ctrl+Backspace  /  Delete", "Delete a word"),
    ("Ctrl+Home  /  End", "Start / end of the note"),
    ("PgUp  /  PgDn", "Page up / down"),
    ("Shift + any move", "Extend the selection"),
];

fn section(title: &'static str, rows: &'static [Shortcut]) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::muted())
                .child(title),
        )
        .children(rows.iter().map(|(keys, what)| {
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .child(
                    div().w(px(150.)).flex_none().child(
                        div()
                            .px(px(5.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(theme::code_bg())
                            .border_1()
                            .border_color(theme::border())
                            .text_size(px(11.))
                            .text_color(theme::ink())
                            .child(*keys),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .text_color(theme::ink())
                        .child(*what),
                )
        }))
}

/// The panel: app navigation first, then the text editor.
pub fn panel() -> impl IntoElement {
    div()
        .mt(px(16.))
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .rounded(px(10.))
        .bg(gpui::white())
        .border_1()
        .border_color(theme::border())
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child("Shortcuts"),
        )
        .child(section("NAVIGATING SCRIBA", APP))
        .child(section("TEXT EDITOR", EDITOR))
}
