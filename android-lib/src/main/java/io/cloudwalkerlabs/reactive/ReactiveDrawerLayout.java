package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.os.Build;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.FrameLayout;
import androidx.core.view.GravityCompat;
import androidx.drawerlayout.widget.DrawerLayout;
import java.lang.ref.WeakReference;

/**
 * Leading-edge navigation drawer host backed by {@link DrawerLayout}.
 *
 * <p>Uses {@link GravityCompat#START} for automatic LTR/RTL edge mirroring,
 * isolates the main content from focus and TalkBack traversal while open, and
 * restores both input focus and accessibility focus to the trigger when
 * dismissed.
 */
public final class ReactiveDrawerLayout extends DrawerLayout {
    private static final float MIN_SCRIM_WIDTH_DP = 56f;
    private static final float DRAWER_ELEVATION_DP = 16f;

    private final Activity activity;
    private final View contentView;
    private final FrameLayout drawerContainer;
    private final int preferredDrawerWidthPx;
    private final int minScrimWidthPx;
    private final NativeCallback onOpened;
    private final NativeCallback onClosed;

    private boolean modalIsolated = false;
    private boolean requestedOpen = false;
    private float lastSlideOffset = 0f;
    private int savedContentImportance = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO;
    private int savedContentFocusability = ViewGroup.FOCUS_BEFORE_DESCENDANTS;
    private WeakReference<View> previousInputFocus = new WeakReference<>(null);
    private WeakReference<View> previousA11yFocus = new WeakReference<>(null);
    private boolean focusCaptured = false;

    private final DrawerListener listener = new SimpleDrawerListener() {
        @Override
        public void onDrawerSlide(View drawerView, float slideOffset) {
            lastSlideOffset = slideOffset;
            if (slideOffset > 0f && !focusCaptured) {
                captureFocusBeforeOpen();
            }
            if (slideOffset == 0f && !requestedOpen && !isDrawerOpen(GravityCompat.START)) {
                reconcileSettledClosed();
            }
        }

        @Override
        public void onDrawerStateChanged(int newState) {
            if (newState == DrawerLayout.STATE_IDLE
                    && !isDrawerOpen(GravityCompat.START)
                    && lastSlideOffset == 0f) {
                reconcileSettledClosed();
            }
        }

        @Override
        public void onDrawerOpened(View drawerView) {
            requestedOpen = true;
            applyModalIsolation(true);
            // Re-apply after DrawerLayout's own open pass updates child importance.
            contentView.setImportantForAccessibility(
                    View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
            moveFocusIntoDrawer();
            onOpened.invoke();
        }

        @Override
        public void onDrawerClosed(View drawerView) {
            reconcileSettledClosed();
        }
    };

    private ReactiveDrawerLayout(
            Activity activity,
            View contentView,
            View drawerContent,
            float drawerWidthDp,
            NativeCallback onOpened,
            NativeCallback onClosed) {
        super(activity);
        this.activity = activity;
        this.contentView = contentView;
        this.onOpened = onOpened;
        this.onClosed = onClosed;

        float density = activity.getResources().getDisplayMetrics().density;
        this.preferredDrawerWidthPx = Math.max(1, Math.round(drawerWidthDp * density));
        this.minScrimWidthPx = Math.round(MIN_SCRIM_WIDTH_DP * density);

        if (contentView.getParent() instanceof ViewGroup parent) {
            parent.removeView(contentView);
        }
        addView(
                contentView,
                new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT));

        this.drawerContainer = new FrameLayout(activity);
        this.drawerContainer.setClickable(true);
        this.drawerContainer.setFocusable(true);
        this.drawerContainer.setElevation(DRAWER_ELEVATION_DP * density);
        if (drawerContent.getParent() instanceof ViewGroup parent) {
            parent.removeView(drawerContent);
        }
        this.drawerContainer.addView(
                drawerContent,
                new FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.MATCH_PARENT));

        LayoutParams drawerLp = new LayoutParams(
                preferredDrawerWidthPx,
                LayoutParams.MATCH_PARENT,
                GravityCompat.START);
        addView(this.drawerContainer, drawerLp);

        addDrawerListener(listener);
    }

    public static ReactiveDrawerLayout create(
            Activity activity,
            View content,
            View drawer,
            float drawerWidthDp,
            NativeCallback onOpened,
            NativeCallback onClosed) {
        return new ReactiveDrawerLayout(
                activity, content, drawer, drawerWidthDp, onOpened, onClosed);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int widthMode = MeasureSpec.getMode(widthMeasureSpec);
        int heightMode = MeasureSpec.getMode(heightMeasureSpec);
        int widthSize = MeasureSpec.getSize(widthMeasureSpec);
        int heightSize = MeasureSpec.getSize(heightMeasureSpec);

        // DrawerLayout requires MeasureSpec.EXACTLY on both axes, whereas Taffy
        // layout passes probe leaves with AT_MOST / UNSPECIFIED. Measure the
        // primary content to resolve non-exact specs before delegating to super.
        if (widthMode != MeasureSpec.EXACTLY || heightMode != MeasureSpec.EXACTLY) {
            contentView.measure(widthMeasureSpec, heightMeasureSpec);
            if (widthMode != MeasureSpec.EXACTLY) {
                widthSize = widthMode == MeasureSpec.AT_MOST
                        ? Math.min(contentView.getMeasuredWidth(), widthSize)
                        : contentView.getMeasuredWidth();
            }
            if (heightMode != MeasureSpec.EXACTLY) {
                heightSize = heightMode == MeasureSpec.AT_MOST
                        ? Math.min(contentView.getMeasuredHeight(), heightSize)
                        : contentView.getMeasuredHeight();
            }
            widthMeasureSpec =
                    MeasureSpec.makeMeasureSpec(Math.max(0, widthSize), MeasureSpec.EXACTLY);
            heightMeasureSpec =
                    MeasureSpec.makeMeasureSpec(Math.max(0, heightSize), MeasureSpec.EXACTLY);
        }

        int availableWidth = MeasureSpec.getSize(widthMeasureSpec);
        if (availableWidth > 0) {
            int maxWidth = Math.max(1, availableWidth - minScrimWidthPx);
            int targetWidth = Math.min(preferredDrawerWidthPx, maxWidth);
            ViewGroup.LayoutParams lp = drawerContainer.getLayoutParams();
            if (lp != null && lp.width != targetWidth) {
                lp.width = targetWidth;
                drawerContainer.setLayoutParams(lp);
            }
        }
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
    }

    public void setDrawerOpen(boolean open) {
        requestedOpen = open;
        boolean currentlyOpen = isDrawerOpen(GravityCompat.START);
        if (open) {
            if (!currentlyOpen) {
                captureFocusBeforeOpen();
                applyModalIsolation(true);
                openDrawer(GravityCompat.START);
            }
        } else {
            closeDrawer(GravityCompat.START);
            // If closed before the first animation frame (or while already
            // settled closed), DrawerLayout will not dispatch onDrawerClosed or
            // a closing STATE_IDLE transition, so reconcile immediately.
            if (!currentlyOpen && !isDrawerVisible(GravityCompat.START)) {
                reconcileSettledClosed();
            }
        }
    }

    public boolean isOpen() {
        return requestedOpen
                || isDrawerOpen(GravityCompat.START)
                || isDrawerVisible(GravityCompat.START);
    }

    private void reconcileSettledClosed() {
        if (!modalIsolated && !focusCaptured && !requestedOpen) {
            return;
        }
        requestedOpen = false;
        applyModalIsolation(false);
        onClosed.invoke();
        restoreCapturedFocus();
    }

    public void release() {
        removeDrawerListener(listener);
        applyModalIsolation(false);
        onOpened.release();
        onClosed.release();
    }

    private void captureFocusBeforeOpen() {
        if (focusCaptured) {
            return;
        }
        focusCaptured = true;
        previousInputFocus = new WeakReference<>(activity.getCurrentFocus());
        previousA11yFocus = new WeakReference<>(findAccessibilityFocusedView(activity));
    }

    private void applyModalIsolation(boolean isolate) {
        if (isolate == modalIsolated) {
            return;
        }
        modalIsolated = isolate;
        if (isolate) {
            savedContentImportance = contentView.getImportantForAccessibility();
            contentView.setImportantForAccessibility(
                    View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
            if (contentView instanceof ViewGroup group) {
                savedContentFocusability = group.getDescendantFocusability();
                group.setDescendantFocusability(ViewGroup.FOCUS_BLOCK_DESCENDANTS);
            }
        } else {
            contentView.setImportantForAccessibility(savedContentImportance);
            if (contentView instanceof ViewGroup group) {
                group.setDescendantFocusability(savedContentFocusability);
            }
        }
    }

    private void moveFocusIntoDrawer() {
        drawerContainer.post(() -> {
            if (!isDrawerOpen(GravityCompat.START)) {
                return;
            }
            View target = findFirstFocusable(drawerContainer);
            if (target == null) {
                target = drawerContainer;
            }
            target.requestFocus();
            target.sendAccessibilityEvent(AccessibilityEvent.TYPE_VIEW_FOCUSED);
            target.performAccessibilityAction(
                    AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
        });
    }

    private void restoreCapturedFocus() {
        final WeakReference<View> inputRef = previousInputFocus;
        final WeakReference<View> a11yRef = previousA11yFocus;
        previousInputFocus = new WeakReference<>(null);
        previousA11yFocus = new WeakReference<>(null);
        focusCaptured = false;

        post(() -> {
            View inputTarget = inputRef.get();
            if (inputTarget != null
                    && inputTarget.isAttachedToWindow()
                    && inputTarget.isShown()
                    && inputTarget.isFocusable()) {
                inputTarget.requestFocus();
            }
            View a11yTarget = a11yRef.get();
            if (a11yTarget != null
                    && a11yTarget.isAttachedToWindow()
                    && a11yTarget.isShown()) {
                a11yTarget.performAccessibilityAction(
                        AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
            }
        });
    }

    private static View findFirstFocusable(View view) {
        if (view == null || view.getVisibility() != View.VISIBLE) {
            return null;
        }
        if (view instanceof ViewGroup group) {
            for (int i = 0; i < group.getChildCount(); i++) {
                View found = findFirstFocusable(group.getChildAt(i));
                if (found != null) {
                    return found;
                }
            }
        }
        if (view.isFocusable() && view.isClickable()) {
            return view;
        }
        return null;
    }

    private static View findAccessibilityFocusedView(Activity activity) {
        Window window = activity.getWindow();
        if (window == null) {
            return null;
        }
        return findAccessibilityFocusedInSubtree(window.getDecorView());
    }

    private static View findAccessibilityFocusedInSubtree(View view) {
        if (view == null) {
            return null;
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.LOLLIPOP
                && view.isAccessibilityFocused()) {
            return view;
        }
        if (view instanceof ViewGroup group) {
            for (int i = 0; i < group.getChildCount(); i++) {
                View found = findAccessibilityFocusedInSubtree(group.getChildAt(i));
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }
}
