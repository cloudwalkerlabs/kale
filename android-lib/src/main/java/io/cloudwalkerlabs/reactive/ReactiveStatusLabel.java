package io.cloudwalkerlabs.reactive;

import android.content.Context;
import android.text.TextUtils;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.widget.TextView;

/** Announces each status update from a polite live region once the label is attached. */
public final class ReactiveStatusLabel extends TextView {
    private CharSequence pendingText;
    private final Runnable publish = this::publishStatus;

    public ReactiveStatusLabel(Context context) {
        super(context);
        setAccessibilityLiveRegion(ACCESSIBILITY_LIVE_REGION_POLITE);
    }

    public void setStatusText(CharSequence text) {
        pendingText = text;
        if (isAttachedToWindow()) {
            scheduleStatus();
        }
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        scheduleStatus();
    }

    @Override
    protected void onDetachedFromWindow() {
        removeCallbacks(publish);
        super.onDetachedFromWindow();
    }

    private void scheduleStatus() {
        removeCallbacks(publish);
        post(publish);
    }

    private void publishStatus() {
        if (pendingText == null || !isAttachedToWindow()) {
            return;
        }
        CharSequence text = pendingText;
        pendingText = null;
        if (!TextUtils.equals(getText(), text)) {
            setText(text);
        } else if (!TextUtils.isEmpty(text)
                && getContext().getSystemService(AccessibilityManager.class).isEnabled()) {
            // A new operation can produce the same words as the previous one.
            // Notify services explicitly because the TextView did not change.
            AccessibilityEvent event = AccessibilityEvent.obtain(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
            event.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_TEXT);
            sendAccessibilityEventUnchecked(event);
        }
    }
}
