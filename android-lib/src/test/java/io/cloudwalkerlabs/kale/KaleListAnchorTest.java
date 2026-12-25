package io.cloudwalkerlabs.kale;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import androidx.recyclerview.widget.RecyclerView;
import org.junit.Test;

public final class KaleListAnchorTest {
    @Test
    public void preLayoutStartsAnchoredUnlessHigherPriorityScrollPending() {
        KaleListAdapter.StartAnchor anchor = new KaleListAdapter.StartAnchor();

        // Before initial layout, prepends or replacements at index 0 stay at start.
        assertTrue(anchor.isAtStart(false, 0, RecyclerView.NO_POSITION, 0f, false));
        assertTrue(anchor.isAtStart(false, 3, RecyclerView.NO_POSITION, 0f, false));

        // Explicit scroll_to / smooth scroll / pending alignment suppresses pinning.
        assertFalse(anchor.isAtStart(false, 3, RecyclerView.NO_POSITION, 0f, true));
    }

    @Test
    public void scrolledAwaySuppressesStartAnchorUntilScrolledBackToTop() {
        KaleListAdapter.StartAnchor anchor = new KaleListAdapter.StartAnchor();

        // Initial layout at row 0, offset 0 -> at start.
        anchor.recordPosition(true, 100, 0, 0f);
        assertTrue(anchor.isAtStart(true, 100, 0, 0f, false));

        // Scrolled 20dp into row 0 -> not at start.
        anchor.recordPosition(true, 100, 0, 20f);
        assertFalse(anchor.isAtStart(true, 100, 0, 20f, false));

        // Scrolled down to row 25 -> not at start (also preserved if temporarily detached).
        anchor.recordPosition(true, 100, 25, 4f);
        assertFalse(anchor.isAtStart(true, 100, 25, 4f, false));
        assertFalse(anchor.isAtStart(false, 100, RecyclerView.NO_POSITION, 0f, false));

        // Scrolled back to row 0 within 0.5dp -> at start again.
        anchor.recordPosition(true, 100, 0, 0.25f);
        assertTrue(anchor.isAtStart(true, 100, 0, 0.25f, false));
        assertTrue(anchor.isAtStart(false, 100, RecyclerView.NO_POSITION, 0f, false));
    }

    @Test
    public void emptyingDatasetRearmsStartAnchoring() {
        KaleListAdapter.StartAnchor anchor = new KaleListAdapter.StartAnchor();

        anchor.recordPosition(true, 100, 40, 10f);
        assertFalse(anchor.isAtStart(true, 100, 40, 10f, false));

        // Dataset becomes empty -> back at start when new items arrive.
        anchor.recordPosition(true, 0, RecyclerView.NO_POSITION, 0f);
        assertTrue(anchor.isAtStart(true, 0, RecyclerView.NO_POSITION, 0f, false));
        assertTrue(anchor.isAtStart(false, 0, RecyclerView.NO_POSITION, 0f, false));
    }

    @Test
    public void explicitScrollUpdatesCachedPositionWhenDetached() {
        KaleListAdapter.StartAnchor anchor = new KaleListAdapter.StartAnchor();

        anchor.recordPosition(true, 100, 0, 0f);
        assertTrue(anchor.isAtStart(false, 100, RecyclerView.NO_POSITION, 0f, false));

        anchor.markExplicitScroll(50, 0f);
        assertFalse(anchor.isAtStart(false, 100, RecyclerView.NO_POSITION, 0f, false));

        anchor.markPinnedToStart();
        assertTrue(anchor.isAtStart(false, 100, RecyclerView.NO_POSITION, 0f, false));
    }
}
