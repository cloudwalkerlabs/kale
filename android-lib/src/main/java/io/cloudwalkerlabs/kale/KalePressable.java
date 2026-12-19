package io.cloudwalkerlabs.kale;

import android.content.Context;
import android.content.res.TypedArray;
import android.widget.Button;
import android.widget.FrameLayout;

public final class KalePressable extends FrameLayout {
    public KalePressable(Context context) {
        super(context);
        TypedArray attrs = context.obtainStyledAttributes(new int[] {android.R.attr.selectableItemBackground});
        setBackground(attrs.getDrawable(0));
        attrs.recycle();
        setFocusable(true);
        setDescendantFocusability(FOCUS_BLOCK_DESCENDANTS);
    }

    @Override
    public CharSequence getAccessibilityClassName() {
        return Button.class.getName();
    }
}
