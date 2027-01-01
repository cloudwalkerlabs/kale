package io.cloudwalkerlabs.kale;

import android.app.Activity;
import android.content.Context;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.widget.FrameLayout;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

/** Hosts a window or page and reports the system insets at its viewport. */
public final class KaleWindowLayout extends FrameLayout {
    private long handle;
    private boolean observeInput;
    private KeyEvent activeKeyEvent;
    private boolean edgeToEdge;
    private boolean windowHost;
    private boolean connected;
    private WindowInsetsCompat windowInsets;
    private final int[] location = new int[2];
    private final int[] rootLocation = new int[2];
    private final android.view.ViewTreeObserver.OnGlobalLayoutListener layoutListener =
            this::updatePageInsets;
    private Insets pendingSafe;
    private Insets pendingIme;
    private boolean boundsScheduled;
    private final Runnable boundsRunnable = this::publishBounds;

    public KaleWindowLayout(Context context) {
        super(context);
    }

    public void connect(long handle, boolean edgeToEdge) {
        WindowCompat.setDecorFitsSystemWindows(((Activity) getContext()).getWindow(), false);
        windowHost = true;
        connectPage(handle, edgeToEdge);
    }

    public void observeInput() {
        observeInput = true;
    }

    boolean observeKeyEvent(KeyEvent event) {
        if (!observeInput || handle == 0 || event == null
                || event.getAction() == KeyEvent.ACTION_MULTIPLE
                || event == activeKeyEvent) {
            return false;
        }
        activeKeyEvent = event;
        try {
            nativeKey(handle, event.getKeyCode(), event.getUnicodeChar(0),
                    event.isCtrlPressed(), event.isShiftPressed(), event.isAltPressed(),
                    event.getAction() == KeyEvent.ACTION_DOWN);
        } catch (Throwable t) {
            if (activeKeyEvent == event) {
                activeKeyEvent = null;
            }
            throw t;
        }
        return true;
    }

    void finishKeyEvent(KeyEvent event) {
        if (activeKeyEvent == event) {
            activeKeyEvent = null;
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        boolean observed = observeKeyEvent(event);
        try {
            return super.dispatchKeyEvent(event);
        } finally {
            if (observed) {
                finishKeyEvent(event);
            }
        }
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        if (observeInput && handle != 0) {
            int action = event.getActionMasked();
            if (action == MotionEvent.ACTION_MOVE || action == MotionEvent.ACTION_CANCEL) {
                for (int i = 0; i < event.getPointerCount() && observeInput && handle != 0; i++) {
                    reportPointer(event, i);
                }
            } else {
                reportPointer(event, event.getActionIndex());
            }
        }
        return super.dispatchTouchEvent(event);
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (observeInput && handle != 0) {
            if (event.getActionMasked() == MotionEvent.ACTION_SCROLL) {
                nativeScroll(handle, event.getAxisValue(MotionEvent.AXIS_HSCROLL),
                        -event.getAxisValue(MotionEvent.AXIS_VSCROLL));
            } else {
                reportPointer(event, event.getActionIndex());
            }
        }
        return super.dispatchGenericMotionEvent(event);
    }

    private void reportPointer(MotionEvent event, int index) {
        nativePointer(handle, event.getActionMasked(), event.getPointerId(index),
                event.getX(index), event.getY(index), event.getButtonState());
    }

    public void connectPage(long handle, boolean edgeToEdge) {
        this.handle = handle;
        this.edgeToEdge = edgeToEdge;
        connected = true;
        ViewCompat.setOnApplyWindowInsetsListener(this, (view, insets) -> {
            windowInsets = insets;
            if (windowHost) {
                applyInsets(insets);
            } else {
                updatePageInsets();
            }
            return insets;
        });
    }

    private void updatePageInsets() {
        if (windowInsets == null || !isShown() || getWidth() == 0 || getHeight() == 0) {
            return;
        }
        // Insets are delivered in window coordinates. Clip them to this
        // viewport, which can be offset by a parent or by the tab bar.
        android.view.View root = getRootView();
        root.getLocationInWindow(rootLocation);
        getLocationInWindow(location);
        int left = location[0] - rootLocation[0];
        int top = location[1] - rootLocation[1];
        applyInsets(windowInsets.inset(Math.max(0, left), Math.max(0, top),
                Math.max(0, root.getWidth() - left - getWidth()),
                Math.max(0, root.getHeight() - top - getHeight())));
    }

    private void applyInsets(WindowInsetsCompat insets) {
        Insets safe = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
        Insets ime = insets.getInsets(WindowInsetsCompat.Type.ime());
        if (!edgeToEdge && (getPaddingLeft() != safe.left || getPaddingTop() != safe.top
                || getPaddingRight() != safe.right || getPaddingBottom() != safe.bottom)) {
            setPadding(safe.left, safe.top, safe.right, safe.bottom);
        }
        pendingSafe = safe;
        pendingIme = ime;
        scheduleBounds();
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        scheduleBounds();
    }

    private void scheduleBounds() {
        if (!connected || handle == 0 || boundsScheduled) {
            return;
        }
        boundsScheduled = true;
        post(boundsRunnable);
    }

    private void publishBounds() {
        boundsScheduled = false;
        if (!connected || handle == 0) {
            return;
        }
        if (pendingSafe != null) {
            Insets safe = pendingSafe;
            Insets ime = pendingIme;
            pendingSafe = null;
            pendingIme = null;
            nativeInsets(handle, safe.left, safe.top, safe.right, safe.bottom,
                    ime.left, ime.top, ime.right, ime.bottom);
        }
        int contentWidth = Math.max(0, getWidth() - getPaddingLeft() - getPaddingRight());
        int contentHeight = Math.max(0, getHeight() - getPaddingTop() - getPaddingBottom());
        if (contentWidth > 0 && contentHeight > 0) {
            nativeBounds(handle, contentWidth, contentHeight);
        }
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        if (connected && !windowHost) {
            getViewTreeObserver().addOnGlobalLayoutListener(layoutListener);
        }
        if (connected) {
            scheduleBounds();
        }
        ViewCompat.requestApplyInsets(this);
    }

    @Override
    protected void onDetachedFromWindow() {
        getViewTreeObserver().removeOnGlobalLayoutListener(layoutListener);
        cancelPublication();
        windowInsets = null;
        super.onDetachedFromWindow();
    }

    private void cancelPublication() {
        removeCallbacks(boundsRunnable);
        boundsScheduled = false;
        pendingSafe = null;
        pendingIme = null;
    }

    public void disconnect() {
        observeInput = false;
        activeKeyEvent = null;
        handle = 0;
        connected = false;
        getViewTreeObserver().removeOnGlobalLayoutListener(layoutListener);
        cancelPublication();
        ViewCompat.setOnApplyWindowInsetsListener(this, null);
    }

    private static native void nativeKey(long handle, int code, int character,
            boolean primary, boolean shift, boolean alt, boolean pressed);

    private static native void nativePointer(long handle, int action, int id,
            float x, float y, int buttons);

    private static native void nativeScroll(long handle, float x, float y);

    private static native void nativeInsets(long handle, int safeLeft, int safeTop,
            int safeRight, int safeBottom, int imeLeft, int imeTop, int imeRight, int imeBottom);

    private static native void nativeBounds(long handle, int contentWidth, int contentHeight);
}
