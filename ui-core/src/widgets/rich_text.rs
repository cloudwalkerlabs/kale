use super::{Color, FontWeight, Label};
use reactive_core::Signal;
use std::ops::Range;
use std::rc::Rc;

/// Inline overrides. Unspecified attributes inherit the label's style.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RichTextStyle {
    pub weight: Option<FontWeight>,
    pub italic: bool,
    pub underline: bool,
    pub color: Option<Color>,
}

/// A nonempty styled range in the UTF-8 bytes of a rich text value.
#[derive(Clone, Debug, PartialEq)]
pub struct RichTextRun {
    pub range: Range<usize>,
    pub style: RichTextStyle,
}

/// Label text with inline styling. Clones share the text and its runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichText(Rc<RichTextContents>);

#[derive(Debug, Default, PartialEq)]
struct RichTextContents {
    text: String,
    runs: Vec<RichTextRun>,
}

impl RichText {
    pub fn builder() -> RichTextBuilder {
        RichTextBuilder::default()
    }

    pub fn text(&self) -> &str {
        &self.0.text
    }

    /// Runs are sorted and disjoint. Gaps use the label's base style.
    pub fn runs(&self) -> &[RichTextRun] {
        &self.0.runs
    }
}

#[derive(Default)]
pub struct RichTextBuilder(RichTextContents);

impl RichTextBuilder {
    pub fn push(&mut self, text: &str) -> &mut Self {
        self.0.text.push_str(text);
        self
    }

    pub fn push_styled(&mut self, text: &str, style: RichTextStyle) -> &mut Self {
        let start = self.0.text.len();
        self.0.text.push_str(text);
        let end = self.0.text.len();
        if start != end && style != RichTextStyle::default() {
            match self.0.runs.last_mut() {
                Some(run) if run.range.end == start && run.style == style => run.range.end = end,
                _ => self.0.runs.push(RichTextRun {
                    range: start..end,
                    style,
                }),
            }
        }
        self
    }

    pub fn build(self) -> RichText {
        RichText(Rc::new(self.0))
    }
}

/// Optional inline formatting support for a platform's native label.
pub trait RichLabel: Label {
    fn rich(text: impl Signal<Value = RichText> + 'static) -> Self;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_merges_adjacent_equal_styles_and_keeps_plain_gaps() {
        let style = RichTextStyle {
            italic: true,
            underline: true,
            ..Default::default()
        };
        let mut builder = RichText::builder();
        builder
            .push("🦀")
            .push_styled("é", style)
            .push_styled("", RichTextStyle::default())
            .push_styled("!", style)
            .push_styled(" ", RichTextStyle::default())
            .push_styled("界", style);
        let content = builder.build();
        assert_eq!(content.text(), "🦀é! 界");
        assert_eq!(
            content.runs(),
            &[
                RichTextRun { range: 4..7, style },
                RichTextRun {
                    range: 8..11,
                    style
                },
            ]
        );
        assert!(RichText::builder().build().runs().is_empty());
    }
}
