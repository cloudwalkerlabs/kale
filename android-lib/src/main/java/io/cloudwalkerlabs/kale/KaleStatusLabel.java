package io.cloudwalkerlabs.kale;

import android.content.Context;
import android.os.Build;
import android.text.TextUtils;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.widget.TextView;

/** Announces each status update from a polite live region once the label is attached. */
public final class KaleStatusLabel extends TextView {
    private CharSequence pendingText;
    private final Runnable publish = this::publishStatus;

    public KaleStatusLabel(Context context) {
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
            AccessibilityEvent event = newContentChangedEvent();
            event.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_TEXT);
            sendAccessibilityEventUnchecked(event);
        }
    }

    @SuppressWarnings("deprecation") // The constructor requires API 30.
    private static AccessibilityEvent newContentChangedEvent() {
        int type = AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return new AccessibilityEvent(type);
        }
        return AccessibilityEvent.obtain(type);
    }
}
