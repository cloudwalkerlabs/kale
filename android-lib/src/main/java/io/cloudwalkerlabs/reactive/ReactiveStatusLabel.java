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
        boolean attached = isAttachedToWindow();
        boolean changed = !TextUtils.equals(getText(), text);
        // Set the text before measurement. An attached TextView reports
        // changed text itself. Queue an event for detached or unchanged text.
        pendingText = !attached || !changed ? text : null;
        if (changed) {
            setText(text);
        }
        if (attached && pendingText != null) {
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
        if (!TextUtils.isEmpty(text)
                && getContext().getSystemService(AccessibilityManager.class).isEnabled()) {
            AccessibilityEvent event = AccessibilityEvent.obtain(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
            event.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_TEXT);
            sendAccessibilityEventUnchecked(event);
        }
    }
}
