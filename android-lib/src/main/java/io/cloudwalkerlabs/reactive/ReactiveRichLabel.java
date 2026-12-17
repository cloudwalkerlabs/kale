package io.cloudwalkerlabs.reactive;

import android.content.Context;
import android.graphics.Typeface;
import android.os.Build;
import android.text.Selection;
import android.text.Spannable;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.TextPaint;
import android.text.TextUtils;
import android.text.style.ForegroundColorSpan;
import android.text.style.MetricAffectingSpan;
import android.text.style.UnderlineSpan;
import android.widget.TextView;

/** Applies Rust's inline style ranges in one JNI call. */
public final class ReactiveRichLabel extends TextView {
    public ReactiveRichLabel(Context context) {
        super(context);
    }

    public void setRichText(CharSequence text, int[] runs) {
        CharSequence previous = getText();
        boolean retainSelection = isTextSelectable() && TextUtils.equals(previous, text);
        int anchor = Selection.getSelectionStart(previous);
        int focus = Selection.getSelectionEnd(previous);
        SpannableString styled = new SpannableString(text);
        for (int i = 0; i < runs.length; i += 5) {
            int start = runs[i];
            int end = runs[i + 1];
            int weight = runs[i + 2];
            int flags = runs[i + 3];
            if (weight != 0 || (flags & 1) != 0) {
                styled.setSpan(new FontSpan(weight, (flags & 1) != 0), start, end,
                        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
            if ((flags & 2) != 0) {
                styled.setSpan(new UnderlineSpan(), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
            if ((flags & 4) != 0) {
                styled.setSpan(new ForegroundColorSpan(runs[i + 4]), start, end,
                        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
        }
        setText(styled);
        if (retainSelection && anchor >= 0 && focus >= 0 && getText() instanceof Spannable) {
            Selection.setSelection((Spannable) getText(), anchor, focus);
        }
    }

    private static final class FontSpan extends MetricAffectingSpan {
        private final int weight;
        private final boolean italic;

        FontSpan(int weight, boolean italic) {
            this.weight = weight;
            this.italic = italic;
        }

        @Override
        public void updateDrawState(TextPaint paint) {
            updateMeasureState(paint);
        }

        @Override
        public void updateMeasureState(TextPaint paint) {
            Typeface base = paint.getTypeface();
            if (base == null) {
                base = Typeface.DEFAULT;
            }
            if (Build.VERSION.SDK_INT >= 28) {
                paint.setTypeface(Typeface.create(base, weight == 0 ? base.getWeight() : weight,
                        italic || base.isItalic()));
            } else {
                boolean bold = weight == 0 ? base.isBold() : weight >= 600;
                int style = (bold ? Typeface.BOLD : Typeface.NORMAL)
                        | (italic || base.isItalic() ? Typeface.ITALIC : Typeface.NORMAL);
                paint.setTypeface(Typeface.create(base, style));
            }
        }
    }
}
