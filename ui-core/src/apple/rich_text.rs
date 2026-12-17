use crate::widgets::{RichText, RichTextStyle};
use objc2_foundation::NSRange;

/// Convert sorted run endpoints in one pass over the document.
pub(crate) fn utf16_runs(content: &RichText) -> impl Iterator<Item = (NSRange, RichTextStyle)> {
    let text = content.text();
    let mut last_end = 0;
    let mut offset = 0;
    content.runs().iter().map(move |run| {
        offset += text[last_end..run.range.start].encode_utf16().count();
        let len = text[run.range.clone()].encode_utf16().count();
        let range = NSRange::new(offset, len);
        offset += len;
        last_end = run.range.end;
        (range, run.style)
    })
}
