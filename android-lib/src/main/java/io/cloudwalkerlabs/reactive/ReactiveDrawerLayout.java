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

    interface TransitionHost {
        boolean isDrawerOpen();

        boolean isDrawerVisible();

        void openDrawer();

        void closeDrawer();

        void captureFocusBeforeOpen();

        void applyModalIsolation(boolean isolate);

        void enforceContentAccessibilityHidden();

        void moveFocusIntoDrawer();

        void notifyOpened();

        void notifyClosed();

        void restoreCapturedFocus();
    }

    /**
     * Pure transition coordinator shared by {@link ReactiveDrawerLayout} and
     * unit tests so interrupted opens, pre-frame closes, and re-opens during
     * an in-flight close stay deterministic.
     */
    static final class TransitionCoordinator {
        private final TransitionHost host;
        private boolean modalIsolated = false;
        private boolean requestedOpen = false;
        private boolean closeInFlight = false;
        // Armed only when setDrawerOpen(true) reverses an outstanding close, so
        // a drawer mounted initially open (where DrawerLayout 1.2.0's first
        // layout skips onDrawerOpened/STATE_IDLE) still dismisses on first tap.
        private boolean pendingReopen = false;
        private boolean focusCaptured = false;
        private float lastSlideOffset = 0f;

        TransitionCoordinator(TransitionHost host) {
            this.host = host;
        }

        boolean isModalIsolated() {
            return modalIsolated;
        }

        boolean isRequestedOpen() {
            return requestedOpen;
        }

        boolean isOpen() {
            return requestedOpen || host.isDrawerOpen() || host.isDrawerVisible();
        }

        void setDrawerOpen(boolean open) {
            boolean wasRequestedOpen = requestedOpen;
            requestedOpen = open;
            boolean currentlyOpen = host.isDrawerOpen();
            if (open) {
                if (closeInFlight) {
                    closeInFlight = false;
                    pendingReopen = true;
                }
                // DrawerLayout 1.2.0 keeps FLAG_IS_OPENED set during an animated
                // close until it settles, so isDrawerOpen() can still be true
                // while closing. Re-invoke openDrawer() whenever the previous
                // request was closed or the drawer is not fully settled open.
                if (!currentlyOpen || !wasRequestedOpen || lastSlideOffset < 1f) {
                    captureFocusIfNeeded();
                    setIsolated(true);
                    host.openDrawer();
                }
            } else {
                pendingReopen = false;
                host.closeDrawer();
                // Check post-call state: before first layout (mFirstLayout == true),
                // DrawerLayout.closeDrawer() clears FLAG_IS_OPENED synchronously
                // without animating or dispatching onDrawerClosed / STATE_IDLE.
                boolean stillClosing = host.isDrawerOpen() || host.isDrawerVisible();
                closeInFlight = stillClosing;
                if (!stillClosing) {
                    reconcileSettledClosed();
                }
            }
        }

        void onDrawerSlide(float slideOffset) {
            lastSlideOffset = slideOffset;
            if (slideOffset > 0f) {
                captureFocusIfNeeded();
            }
            if (slideOffset == 0f
                    && !pendingReopen
                    && !requestedOpen
                    && !host.isDrawerOpen()) {
                reconcileSettledClosed();
            }
        }

        void onDrawerStateChanged(int newState) {
            if (newState != DrawerLayout.STATE_IDLE) {
                return;
            }
            if (host.isDrawerOpen() && lastSlideOffset >= 1f) {
                // DrawerLayout 1.2.0 skips dispatchOnDrawerOpened when
                // FLAG_IS_OPENED was never cleared during a reversed close.
                // Clear pendingReopen once settled open so a subsequent native
                // dismissal is not mistaken for a pending reopen.
                pendingReopen = false;
                closeInFlight = false;
                return;
            }
            if (!host.isDrawerOpen() && lastSlideOffset == 0f) {
                closeInFlight = false;
                if (pendingReopen) {
                    pendingReopen = false;
                    captureFocusIfNeeded();
                    setIsolated(true);
                    host.openDrawer();
                } else {
                    reconcileSettledClosed();
                }
            }
        }

        void onDrawerOpened() {
            lastSlideOffset = 1f;
            pendingReopen = false;
            closeInFlight = false;
            if (!requestedOpen) {
                // User opened via edge-swipe; sync requested state.
                requestedOpen = true;
            }
            setIsolated(true);
            host.enforceContentAccessibilityHidden();
            host.moveFocusIntoDrawer();
            host.notifyOpened();
        }

        void onDrawerClosed() {
            lastSlideOffset = 0f;
            closeInFlight = false;
            if (pendingReopen) {
                // An explicit app reopen arrived while a previous close was finishing.
                pendingReopen = false;
                captureFocusIfNeeded();
                setIsolated(true);
                host.openDrawer();
                return;
            }
            reconcileSettledClosed();
        }

        void release() {
            requestedOpen = false;
            closeInFlight = false;
            pendingReopen = false;
            focusCaptured = false;
            setIsolated(false);
        }

        private void captureFocusIfNeeded() {
            if (!focusCaptured) {
                focusCaptured = true;
                host.captureFocusBeforeOpen();
            }
        }

        private void setIsolated(boolean isolate) {
            if (isolate == modalIsolated) {
                return;
            }
            modalIsolated = isolate;
            host.applyModalIsolation(isolate);
        }

        private void reconcileSettledClosed() {
            if (!modalIsolated && !focusCaptured && !requestedOpen) {
                return;
            }
            requestedOpen = false;
            focusCaptured = false;
            setIsolated(false);
            host.notifyClosed();
            host.restoreCapturedFocus();
        }
    }

    private final Activity activity;
    private final View contentView;
    private final FrameLayout drawerContainer;
    private final int preferredDrawerWidthPx;
    private final int minScrimWidthPx;
    private final NativeCallback onOpened;
    private final NativeCallback onClosed;

    private int savedContentImportance = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO;
    private int savedContentFocusability = ViewGroup.FOCUS_BEFORE_DESCENDANTS;
    private WeakReference<View> previousInputFocus = new WeakReference<>(null);
    private WeakReference<View> previousA11yFocus = new WeakReference<>(null);

    private final TransitionCoordinator coordinator = new TransitionCoordinator(new TransitionHost() {
        @Override
        public boolean isDrawerOpen() {
            return ReactiveDrawerLayout.this.isDrawerOpen(GravityCompat.START);
        }

        @Override
        public boolean isDrawerVisible() {
            return ReactiveDrawerLayout.this.isDrawerVisible(GravityCompat.START);
        }

        @Override
        public void openDrawer() {
            ReactiveDrawerLayout.this.openDrawer(GravityCompat.START);
        }

        @Override
        public void closeDrawer() {
            ReactiveDrawerLayout.this.closeDrawer(GravityCompat.START);
        }

        @Override
        public void captureFocusBeforeOpen() {
            previousInputFocus = new WeakReference<>(activity.getCurrentFocus());
            previousA11yFocus = new WeakReference<>(findAccessibilityFocusedView(activity));
        }

        @Override
        public void applyModalIsolation(boolean isolate) {
            applyContentIsolation(isolate);
        }

        @Override
        public void enforceContentAccessibilityHidden() {
            // Re-apply after DrawerLayout's own open pass updates child importance.
            contentView.setImportantForAccessibility(
                    View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        }

        @Override
        public void moveFocusIntoDrawer() {
            ReactiveDrawerLayout.this.moveFocusIntoDrawer();
        }

        @Override
        public void notifyOpened() {
            onOpened.invoke();
        }

        @Override
        public void notifyClosed() {
            onClosed.invoke();
        }

        @Override
        public void restoreCapturedFocus() {
            ReactiveDrawerLayout.this.restoreCapturedFocus();
        }
    });

    private final DrawerListener listener = new SimpleDrawerListener() {
        @Override
        public void onDrawerSlide(View drawerView, float slideOffset) {
            coordinator.onDrawerSlide(slideOffset);
        }

        @Override
        public void onDrawerStateChanged(int newState) {
            coordinator.onDrawerStateChanged(newState);
        }

        @Override
        public void onDrawerOpened(View drawerView) {
            coordinator.onDrawerOpened();
        }

        @Override
        public void onDrawerClosed(View drawerView) {
            coordinator.onDrawerClosed();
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
        coordinator.setDrawerOpen(open);
    }

    public boolean isOpen() {
        return coordinator.isOpen();
    }

    public void release() {
        removeDrawerListener(listener);
        coordinator.release();
        onOpened.release();
        onClosed.release();
    }

    private void applyContentIsolation(boolean isolate) {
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
