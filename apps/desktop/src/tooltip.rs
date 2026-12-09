//! One parametric tooltip, reused for every control that needs one: a
//! title, an optional explanation and an optional keyboard shortcut.
//!
//! ```ignore
//! div().id("new").tooltip(Tooltip::new("New note").shortcut("Ctrl+N").build())
//! ```

use crate::theme;
use gpui::{AnyView, App, Context, FontWeight, SharedString, Window, div, prelude::*, px};

#[derive(Clone)]
pub struct Tooltip {
    title: SharedString,
    detail: Option<SharedString>,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            detail: None,
            shortcut: None,
        }
    }

    /// A short explanation under the title.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The keyboard shortcut, shown as a key cap beside the title.
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// The builder GPUI's `.tooltip(…)` expects.
    pub fn build(self) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // transparent padding: GPUI puts the tooltip 1 px from the cursor
        div().pt(px(16.)).pl(px(4.)).pr(px(4.)).pb(px(4.)).child(
            div()
                // GPUI lays tooltips out at their minimum size, which cuts
                // a wrapped explanation to one line: give it a set width
                .when(self.detail.is_some(), |d| d.w(px(230.)))
                .px(px(8.))
                .py(px(5.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .rounded(px(6.))
                .bg(theme::ink())
                .shadow_md()
                .font_family(theme::UI_FONT)
                .text_size(px(12.))
                .text_color(gpui::white())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(self.title.clone()))
                        .children(self.shortcut.clone().map(|keys| {
                            div()
                                .px(px(5.))
                                .rounded(px(4.))
                                .bg(theme::tooltip_key())
                                .text_size(px(11.))
                                .child(keys)
                        })),
                )
                .children(self.detail.clone().map(|d| {
                    div()
                        .text_size(px(11.5))
                        .line_height(px(15.))
                        .text_color(theme::tooltip_detail())
                        .child(d)
                })),
        )
    }
}
