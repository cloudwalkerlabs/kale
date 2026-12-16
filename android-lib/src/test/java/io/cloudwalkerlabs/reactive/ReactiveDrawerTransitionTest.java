package io.cloudwalkerlabs.reactive;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import androidx.drawerlayout.widget.DrawerLayout;
import org.junit.Test;

public final class ReactiveDrawerTransitionTest {
    private static class FakeHost implements ReactiveDrawerLayout.TransitionHost {
        boolean drawerOpenFlag = false;
        boolean drawerVisibleFlag = false;
        int openCalls = 0;
        int closeCalls = 0;
        int isolateTrueCalls = 0;
        int isolateFalseCalls = 0;
        int openedCallbacks = 0;
        int closedCallbacks = 0;
        int focusCaptures = 0;
        int focusRestores = 0;

        @Override
        public boolean isDrawerOpen() {
            return drawerOpenFlag;
        }

        @Override
        public boolean isDrawerVisible() {
            return drawerVisibleFlag;
        }

        @Override
        public void openDrawer() {
            openCalls++;
        }

        @Override
        public void closeDrawer() {
            closeCalls++;
        }

        @Override
        public void captureFocusBeforeOpen() {
            focusCaptures++;
        }

        @Override
        public void applyModalIsolation(boolean isolate) {
            if (isolate) {
                isolateTrueCalls++;
            } else {
                isolateFalseCalls++;
            }
        }

        @Override
        public void enforceContentAccessibilityHidden() {}

        @Override
        public void moveFocusIntoDrawer() {}

        @Override
        public void notifyOpened() {
            openedCallbacks++;
        }

        @Override
        public void notifyClosed() {
            closedCallbacks++;
        }

        @Override
        public void restoreCapturedFocus() {
            focusRestores++;
        }
    }

    @Test
    public void reopenDuringInFlightCloseReversesCloseInsteadOfDroppingRequest() {
        FakeHost host = new FakeHost();
        ReactiveDrawerLayout.TransitionCoordinator coordinator =
                new ReactiveDrawerLayout.TransitionCoordinator(host);

        // 1. Open and settle fully open.
        coordinator.setDrawerOpen(true);
        host.drawerOpenFlag = true;
        host.drawerVisibleFlag = true;
        coordinator.onDrawerSlide(1.0f);
        coordinator.onDrawerOpened();
        assertEquals(1, host.openCalls);
        assertTrue(coordinator.isModalIsolated());
        assertEquals(1, host.openedCallbacks);

        // 2. Start closing; DrawerLayout 1.2.0 keeps FLAG_IS_OPENED set during
        //    the close animation until it settles.
        coordinator.setDrawerOpen(false);
        assertEquals(1, host.closeCalls);
        coordinator.onDrawerSlide(0.5f);
        assertTrue(host.drawerOpenFlag);

        // 3. Re-open while close animation is still in flight.
        coordinator.setDrawerOpen(true);
        assertEquals(2, host.openCalls);
        assertTrue(coordinator.isRequestedOpen());
        assertTrue(coordinator.isModalIsolated());
        assertEquals(0, host.closedCallbacks);

        // Even if a stale onDrawerClosed fires, it must not emit closed to Rust
        // and must re-open instead.
        host.drawerOpenFlag = false;
        host.drawerVisibleFlag = false;
        coordinator.onDrawerClosed();
        assertEquals(3, host.openCalls);
        assertEquals(0, host.closedCallbacks);
        assertTrue(coordinator.isModalIsolated());
    }

    @Test
    public void interruptedOpenClearsIsolationAndRestoresFocus() {
        FakeHost host = new FakeHost();
        ReactiveDrawerLayout.TransitionCoordinator coordinator =
                new ReactiveDrawerLayout.TransitionCoordinator(host);

        coordinator.setDrawerOpen(true);
        host.drawerVisibleFlag = true;
        coordinator.onDrawerSlide(0.3f);
        assertTrue(coordinator.isModalIsolated());

        // Press Back mid-slide; DrawerLayout 1.2.0 settles idle without
        // dispatching onDrawerClosed because it never reached fully open.
        coordinator.setDrawerOpen(false);
        host.drawerVisibleFlag = false;
        coordinator.onDrawerSlide(0.0f);
        coordinator.onDrawerStateChanged(DrawerLayout.STATE_IDLE);

        assertFalse(coordinator.isModalIsolated());
        assertEquals(1, host.closedCallbacks);
        assertEquals(1, host.focusRestores);
    }

    @Test
    public void closeBeforeFirstAnimationFrameReconcilesImmediately() {
        FakeHost host = new FakeHost();
        ReactiveDrawerLayout.TransitionCoordinator coordinator =
                new ReactiveDrawerLayout.TransitionCoordinator(host);

        coordinator.setDrawerOpen(true);
        assertTrue(coordinator.isModalIsolated());

        // Close before any animation frame (neither open nor visible yet).
        coordinator.setDrawerOpen(false);
        assertEquals(1, host.closeCalls);
        assertFalse(coordinator.isModalIsolated());
        assertEquals(1, host.closedCallbacks);
        assertEquals(1, host.focusRestores);
    }

    @Test
    public void nativeDismissalOfOpenDrawerClosesAndClearsIsolation() {
        FakeHost host = new FakeHost();
        ReactiveDrawerLayout.TransitionCoordinator coordinator =
                new ReactiveDrawerLayout.TransitionCoordinator(host);

        // 1. Open and settle fully open.
        coordinator.setDrawerOpen(true);
        host.drawerOpenFlag = true;
        host.drawerVisibleFlag = true;
        coordinator.onDrawerSlide(1.0f);
        coordinator.onDrawerOpened();
        assertEquals(1, host.openCalls);
        assertTrue(coordinator.isModalIsolated());

        // 2. User taps scrim or swipes drawer shut: DrawerLayout closes directly
        //    and dispatches onDrawerClosed without any preceding setDrawerOpen(false).
        coordinator.onDrawerSlide(0.4f);
        host.drawerOpenFlag = false;
        host.drawerVisibleFlag = false;
        coordinator.onDrawerSlide(0.0f);
        coordinator.onDrawerClosed();
        coordinator.onDrawerStateChanged(DrawerLayout.STATE_IDLE);

        // Must NOT reopen; must clear isolation, notify Rust once, and restore focus.
        assertEquals(1, host.openCalls);
        assertFalse(coordinator.isRequestedOpen());
        assertFalse(coordinator.isModalIsolated());
        assertEquals(1, host.closedCallbacks);
        assertEquals(1, host.focusRestores);
    }

    @Test
    public void reversedCloseSettlesOpenThenNativeDismissalCloses() {
        FakeHost host = new FakeHost();
        ReactiveDrawerLayout.TransitionCoordinator coordinator =
                new ReactiveDrawerLayout.TransitionCoordinator(host);

        // 1. Open and settle fully open.
        coordinator.setDrawerOpen(true);
        host.drawerOpenFlag = true;
        host.drawerVisibleFlag = true;
        coordinator.onDrawerSlide(1.0f);
        coordinator.onDrawerOpened();
        assertEquals(1, host.openCalls);

        // 2. Start app-driven close, then reverse with setDrawerOpen(true)
        //    while FLAG_IS_OPENED is still set.
        coordinator.setDrawerOpen(false);
        coordinator.onDrawerSlide(0.5f);
        coordinator.setDrawerOpen(true);
        assertEquals(2, host.openCalls);

        // 3. Reversal settles open; DrawerLayout 1.2.0 skips onDrawerOpened
        //    because FLAG_IS_OPENED was never cleared, emitting only slide=1
        //    and STATE_IDLE.
        coordinator.onDrawerSlide(1.0f);
        coordinator.onDrawerStateChanged(DrawerLayout.STATE_IDLE);
        assertTrue(coordinator.isModalIsolated());
        assertEquals(2, host.openCalls);

        // 4. Now user taps the scrim to dismiss natively.
        coordinator.onDrawerSlide(0.4f);
        host.drawerOpenFlag = false;
        host.drawerVisibleFlag = false;
        coordinator.onDrawerSlide(0.0f);
        coordinator.onDrawerClosed();
        coordinator.onDrawerStateChanged(DrawerLayout.STATE_IDLE);

        // Must NOT reopen (stays at 2 openCalls); clears isolation and notifies Rust.
        assertEquals(2, host.openCalls);
        assertFalse(coordinator.isRequestedOpen());
        assertFalse(coordinator.isModalIsolated());
        assertEquals(1, host.closedCallbacks);
        assertEquals(1, host.focusRestores);
    }

    @Test
    public void mountOpenWithoutOpeningCallbacksDismissesNatively() {
        FakeHost host = new FakeHost();
        ReactiveDrawerLayout.TransitionCoordinator coordinator =
                new ReactiveDrawerLayout.TransitionCoordinator(host);

        // 1. Mount initially open: DrawerLayout 1.2.0's first-layout path sets
        //    the open flag and offset directly without dispatching
        //    onDrawerOpened or STATE_IDLE.
        coordinator.setDrawerOpen(true);
        host.drawerOpenFlag = true;
        host.drawerVisibleFlag = true;
        assertEquals(1, host.openCalls);
        assertTrue(coordinator.isModalIsolated());

        // 2. First user scrim tap dismisses natively without any prior opening
        //    callbacks or setDrawerOpen(false).
        coordinator.onDrawerSlide(0.5f);
        host.drawerOpenFlag = false;
        host.drawerVisibleFlag = false;
        coordinator.onDrawerSlide(0.0f);
        coordinator.onDrawerClosed();
        coordinator.onDrawerStateChanged(DrawerLayout.STATE_IDLE);

        // Must NOT reopen (stays at 1 openCall); clears isolation and notifies Rust.
        assertEquals(1, host.openCalls);
        assertFalse(coordinator.isRequestedOpen());
        assertFalse(coordinator.isModalIsolated());
        assertEquals(1, host.closedCallbacks);
        assertEquals(1, host.focusRestores);
    }

    @Test
    public void preLayoutOpenThenCloseReconcilesSynchronously() {
        // Before first layout (mFirstLayout == true), DrawerLayout.openDrawer()
        // sets FLAG_IS_OPENED synchronously and closeDrawer() clears it
        // synchronously without dispatching onDrawerClosed or STATE_IDLE.
        FakeHost host = new FakeHost() {
            @Override
            public void openDrawer() {
                super.openDrawer();
                drawerOpenFlag = true;
                drawerVisibleFlag = true;
            }

            @Override
            public void closeDrawer() {
                super.closeDrawer();
                drawerOpenFlag = false;
                drawerVisibleFlag = false;
            }
        };
        ReactiveDrawerLayout.TransitionCoordinator coordinator =
                new ReactiveDrawerLayout.TransitionCoordinator(host);

        coordinator.setDrawerOpen(true);
        assertTrue(host.drawerOpenFlag);
        assertTrue(coordinator.isModalIsolated());

        coordinator.setDrawerOpen(false);
        assertFalse(host.drawerOpenFlag);
        assertFalse(coordinator.isRequestedOpen());
        assertFalse(coordinator.isModalIsolated());
        assertEquals(1, host.closedCallbacks);
        assertEquals(1, host.focusRestores);

        // Re-opening after synchronous pre-layout close must not arm
        // pendingReopen (no close is in flight).
        coordinator.setDrawerOpen(true);
        assertEquals(2, host.openCalls);
        assertTrue(coordinator.isModalIsolated());
    }
}
