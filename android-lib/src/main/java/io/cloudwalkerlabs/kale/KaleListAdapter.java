package io.cloudwalkerlabs.kale;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import androidx.annotation.NonNull;
import androidx.recyclerview.widget.ItemTouchHelper;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.LinearSmoothScroller;
import androidx.recyclerview.widget.RecyclerView;

/**
 * A {@link RecyclerView} adapter whose rows are Rust components. Each view holder
 * is a {@link FrameLayout} that hosts the native view of one row; Rust creates the
 * row on the holder's first bind and hands it a new item on every later bind.
 *
 * <p>The adapter tells Rust when the RecyclerView drops a holder, so the row's
 * component can be disposed: when the recycled view pool is full, when a holder
 * fails to recycle, and when the pool is cleared.
 */
public final class KaleListAdapter extends RecyclerView.Adapter<KaleListAdapter.Holder> {
    /** Owned by Rust; zero once the list is disposed. */
    long nativeHandle;

    /** Set by Rust before it notifies the adapter of a change. */
    int itemCount;

    private final boolean horizontal;
    private RecyclerView view;
    private LinearLayoutManager layout;
    private ItemTouchHelper swipeHelper;
    boolean reportScroll;
    private int alignPosition = RecyclerView.NO_POSITION;
    private int alignment;
    private boolean pendingLayoutScroll;
    private final StartAnchor startAnchor = new StartAnchor();
    private final Runnable scrollReport = this::publishScroll;

    /**
     * Tracks whether the list is anchored at the start (index 0, offset <= 0.5dp)
     * across pre-layout mounts, scrolls, temporary detachments, and explicit
     * scroll requests.
     */
    static final class StartAnchor {
        static final float START_EPSILON_DP = 0.5f;

        private boolean laidOut;
        private boolean lastAtStart = true;

        void recordPosition(
                boolean hasLayout, int itemCount, int firstVisible, float leadingOffsetDp) {
            if (!hasLayout) {
                return;
            }
            laidOut = true;
            if (itemCount <= 0 || firstVisible == RecyclerView.NO_POSITION) {
                lastAtStart = true;
            } else {
                lastAtStart = firstVisible == 0 && leadingOffsetDp <= START_EPSILON_DP;
            }
        }

        boolean isAtStart(
                boolean hasLayout,
                int itemCount,
                int firstVisible,
                float leadingOffsetDp,
                boolean hasHigherPriorityScroll) {
            if (hasHigherPriorityScroll) {
                return false;
            }
            if (!laidOut) {
                return true;
            }
            if (hasLayout) {
                if (itemCount <= 0 || firstVisible == RecyclerView.NO_POSITION) {
                    return true;
                }
                return firstVisible == 0 && leadingOffsetDp <= START_EPSILON_DP;
            }
            return lastAtStart;
        }

        void markPinnedToStart() {
            lastAtStart = true;
        }

        void markExplicitScroll(int position, float offsetDp) {
            lastAtStart = position == 0 && offsetDp <= START_EPSILON_DP;
        }
    }

    private boolean hasLayoutGeometry() {
        return view != null
                && view.isAttachedToWindow()
                && view.getWidth() > 0
                && view.getHeight() > 0
                && (itemCount == 0 || layout.getChildCount() > 0);
    }

    private boolean hasHigherPriorityScroll() {
        return pendingLayoutScroll
                || alignPosition != RecyclerView.NO_POSITION
                || (layout != null && layout.isSmoothScrolling());
    }

    private float leadingOffsetDp(int first) {
        if (first == RecyclerView.NO_POSITION || view == null || layout == null) {
            return 0f;
        }
        View child = layout.findViewByPosition(first);
        if (child == null) {
            return 0f;
        }
        int offsetPx;
        if (horizontal) {
            boolean rtl = layout.getLayoutDirection() == View.LAYOUT_DIRECTION_RTL;
            offsetPx = rtl
                    ? layout.getDecoratedRight(child) - (view.getWidth() - view.getPaddingRight())
                    : view.getPaddingLeft() - layout.getDecoratedLeft(child);
        } else {
            offsetPx = view.getPaddingTop() - layout.getDecoratedTop(child);
        }
        return Math.max(offsetPx, 0) / view.getResources().getDisplayMetrics().density;
    }

    private void recordStartPosition() {
        if (layout == null) {
            return;
        }
        boolean hasLayout = hasLayoutGeometry();
        int first = hasLayout ? layout.findFirstVisibleItemPosition() : RecyclerView.NO_POSITION;
        startAnchor.recordPosition(hasLayout, itemCount, first, leadingOffsetDp(first));
    }

    /** Called by Rust before notifying adapter edits to check start-of-list anchoring. */
    boolean isAtStart() {
        if (layout == null) {
            return true;
        }
        boolean hasLayout = hasLayoutGeometry();
        int first = hasLayout ? layout.findFirstVisibleItemPosition() : RecyclerView.NO_POSITION;
        return startAnchor.isAtStart(
                hasLayout, itemCount, first, leadingOffsetDp(first), hasHigherPriorityScroll());
    }

    /**
     * Called by Rust right after notifying adapter edits that changed index 0
     * while the list was at the start and no higher-priority scroll is pending.
     */
    void pinToStart() {
        if (layout == null || itemCount <= 0 || hasHigherPriorityScroll()) {
            return;
        }
        layout.scrollToPositionWithOffset(0, 0);
        startAnchor.markPinnedToStart();
        scheduleScrollReport();
    }

    void scheduleScrollReport() {
        if (reportScroll) {
            view.removeCallbacks(scrollReport);
            view.post(scrollReport);
        }
    }

    private void publishScroll() {
        if (nativeHandle == 0 || !view.isAttachedToWindow()
                || view.getWidth() == 0 || view.getHeight() == 0
                || view.isLayoutRequested() || view.hasPendingAdapterUpdates()) {
            return;
        }
        if (alignPosition != RecyclerView.NO_POSITION) {
            View target = layout.findViewByPosition(alignPosition);
            alignPosition = RecyclerView.NO_POSITION;
            if (target != null) {
                int delta = horizontal
                        ? -distanceToFit(layout.getDecoratedLeft(target), layout.getDecoratedRight(target),
                                view.getPaddingLeft(), view.getWidth() - view.getPaddingRight(), alignment)
                        : -distanceToFit(layout.getDecoratedTop(target), layout.getDecoratedBottom(target),
                                view.getPaddingTop(), view.getHeight() - view.getPaddingBottom(), alignment);
                view.scrollBy(horizontal ? delta : 0, horizontal ? 0 : delta);
            }
        }
        int first = layout.findFirstVisibleItemPosition();
        int last = layout.findLastVisibleItemPosition();
        nativeScroll(nativeHandle, itemCount, first, last,
                leadingOffsetDp(first),
                view.getScrollState() != RecyclerView.SCROLL_STATE_IDLE,
                horizontal ? view.canScrollHorizontally(-1) : view.canScrollVertically(-1),
                horizontal ? view.canScrollHorizontally(1) : view.canScrollVertically(1));
    }

    void scrollTo(int position, int align, boolean animated, float offset) {
        alignPosition = RecyclerView.NO_POSITION;
        // Only a position jump needs a layout pass. A smooth scroll can finish
        // entirely through scroll callbacks, so use the layout manager's state.
        pendingLayoutScroll = !animated;
        startAnchor.markExplicitScroll(position, offset);
        view.stopScroll();
        if (animated) {
            LinearSmoothScroller scroller = new LinearSmoothScroller(view.getContext()) {
                @Override
                public int calculateDtToFit(int start, int end, int leading, int trailing, int snap) {
                    return distanceToFit(start, end, leading, trailing, align);
                }
            };
            scroller.setTargetPosition(position);
            layout.startSmoothScroll(scroller);
        } else {
            if (align != 0) {
                alignPosition = position;
                alignment = align;
            }
            layout.scrollToPositionWithOffset(position,
                    -Math.round(offset * view.getResources().getDisplayMetrics().density));
        }
    }

    private static int distanceToFit(int start, int end, int leading, int trailing, int align) {
        int space = (trailing - leading) - (end - start);
        return leading - start + (align == 1 ? space / 2 : align == 2 ? space : 0);
    }

    public KaleListAdapter(boolean horizontal) {
        this.horizontal = horizontal;
    }

    /** Creates a RecyclerView with a linear layout showing this adapter. */
    public RecyclerView createView(Context context) {
        view = new RecyclerView(context) {
            @Override
            protected void onLayout(boolean changed, int left, int top, int right, int bottom) {
                super.onLayout(changed, left, top, right, bottom);
                pendingLayoutScroll = false;
                recordStartPosition();
                scheduleScrollReport();
            }
        };
        layout = new LinearLayoutManager(
                context,
                horizontal ? RecyclerView.HORIZONTAL : RecyclerView.VERTICAL,
                false);
        view.setLayoutManager(layout);
        view.addOnScrollListener(new RecyclerView.OnScrollListener() {
            @Override
            public void onScrolled(@NonNull RecyclerView recycler, int dx, int dy) {
                recordStartPosition();
                scheduleScrollReport();
            }

            @Override
            public void onScrollStateChanged(@NonNull RecyclerView recycler, int state) {
                scheduleScrollReport();
            }
        });
        view.setRecycledViewPool(new Pool(this));
        view.setAdapter(this);
        return view;
    }

    void setSwipeEnabled(boolean enabled) {
        if (swipeHelper != null) {
            swipeHelper.attachToRecyclerView(null);
            swipeHelper = null;
        }
        if (enabled) {
            swipeHelper = new ItemTouchHelper(new SwipeCallback());
            swipeHelper.attachToRecyclerView(view);
        }
    }

    private final class SwipeCallback extends ItemTouchHelper.SimpleCallback {
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private RecyclerView.ViewHolder active;
        private String title;

        SwipeCallback() {
            super(0, ItemTouchHelper.START);
        }

        @Override
        public int getSwipeDirs(@NonNull RecyclerView recycler, @NonNull RecyclerView.ViewHolder holder) {
            if (nativeHandle == 0 || holder.getBindingAdapter() != KaleListAdapter.this
                    || (active != null && active != holder)) {
                return 0;
            }
            // ItemTouchHelper queries eligibility before entering the swipe state.
            if (active != holder) {
                title = nativeStartSwipe(nativeHandle, ((Holder) holder).row);
            }
            return title == null ? 0 : super.getSwipeDirs(recycler, holder);
        }

        @Override
        public void onSelectedChanged(RecyclerView.ViewHolder holder, int state) {
            if (state == ItemTouchHelper.ACTION_STATE_SWIPE) {
                active = holder;
            }
            super.onSelectedChanged(holder, state);
        }

        @Override
        public boolean onMove(@NonNull RecyclerView recycler, @NonNull RecyclerView.ViewHolder from,
                @NonNull RecyclerView.ViewHolder to) {
            return false;
        }

        @Override
        public void onSwiped(@NonNull RecyclerView.ViewHolder holder, int direction) {
            boolean removed = active == holder && nativeHandle != 0
                    && nativeFinishSwipe(nativeHandle, ((Holder) holder).row);
            active = null;
            title = null;
            if (!removed && nativeHandle != 0) {
                // A refresh or another command can invalidate an in-flight swipe.
                // Reset the helper's pending removal and snap the row back.
                setSwipeEnabled(true);
            }
        }

        @Override
        public void clearView(@NonNull RecyclerView recycler, @NonNull RecyclerView.ViewHolder holder) {
            super.clearView(recycler, holder);
            if (holder == active) {
                active = null;
                title = null;
            }
        }

        @Override
        public void onChildDraw(@NonNull Canvas canvas, @NonNull RecyclerView recycler,
                @NonNull RecyclerView.ViewHolder holder, float dx, float dy,
                int state, boolean isActive) {
            if (holder == active && title != null && dx != 0) {
                View row = holder.itemView;
                boolean towardLeft = dx < 0;
                float edge = towardLeft ? row.getRight() : row.getLeft();
                float left = towardLeft ? edge + dx : edge;
                float right = towardLeft ? edge : edge + dx;
                canvas.save();
                canvas.clipRect(left, row.getTop(), right, row.getBottom());
                paint.setColor(0xff175b9c);
                canvas.drawPaint(paint);
                paint.setColor(Color.WHITE);
                DisplayMetrics metrics = row.getResources().getDisplayMetrics();
                paint.setTextSize(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 14, metrics));
                paint.setTextAlign(towardLeft ? Paint.Align.RIGHT : Paint.Align.LEFT);
                float inset = 16 * metrics.density;
                float baseline = (row.getTop() + row.getBottom() - paint.ascent() - paint.descent()) / 2;
                canvas.drawText(title, towardLeft ? edge - inset : edge + inset, baseline, paint);
                canvas.restore();
            }
            super.onChildDraw(canvas, recycler, holder, dx, dy, state, isActive);
        }
    }

    @Override
    public int getItemCount() {
        return nativeHandle == 0 ? 0 : itemCount;
    }

    @NonNull
    @Override
    public Holder onCreateViewHolder(@NonNull ViewGroup parent, int viewType) {
        FrameLayout frame = new FrameLayout(parent.getContext());
        frame.setLayoutParams(new RecyclerView.LayoutParams(crossSize(), mainSize()));
        return new Holder(frame);
    }

    @Override
    public void onBindViewHolder(@NonNull Holder holder, int position) {
        if (nativeHandle != 0) {
            holder.row = nativeBind(nativeHandle, holder.row, holder.itemView, position);
        }
    }

    @Override
    public boolean onFailedToRecycleView(@NonNull Holder holder) {
        release(holder);
        return false;
    }

    /**
     * Called by Rust when items stayed but their content changed. The payload
     * makes the RecyclerView rebind the same holders rather than swap in new
     * ones, so each row only takes its new item.
     */
    void notifyContentChanged(int index, int count) {
        notifyItemRangeChanged(index, count, CONTENT_CHANGED);
    }

    private static final Object CONTENT_CHANGED = new Object();

    /** Called by Rust to put a new row's view in its holder. */
    void attachRow(View frame, View row) {
        ((FrameLayout) frame).addView(row, new FrameLayout.LayoutParams(crossSize(), mainSize()));
    }

    /** Width of a row: it fills a vertical list across. */
    private int crossSize() {
        return horizontal ? ViewGroup.LayoutParams.WRAP_CONTENT : ViewGroup.LayoutParams.MATCH_PARENT;
    }

    /** Height of a row: it fills a horizontal list across. */
    private int mainSize() {
        return horizontal ? ViewGroup.LayoutParams.MATCH_PARENT : ViewGroup.LayoutParams.WRAP_CONTENT;
    }

    private void release(RecyclerView.ViewHolder viewHolder) {
        Holder holder = (Holder) viewHolder;
        long row = holder.row;
        holder.row = 0;
        ((FrameLayout) holder.itemView).removeAllViews();
        if (row != 0 && nativeHandle != 0) {
            nativeRelease(nativeHandle, row);
        }
    }

    public static final class Holder extends RecyclerView.ViewHolder {
        /** The Rust row this holder shows; zero until its first bind. */
        long row;

        Holder(@NonNull View itemView) {
            super(itemView);
        }
    }

    /** Releases the rows of holders the pool lets go. */
    private static final class Pool extends RecyclerView.RecycledViewPool {
        private final KaleListAdapter adapter;

        Pool(KaleListAdapter adapter) {
            this.adapter = adapter;
        }

        @Override
        public void putRecycledView(RecyclerView.ViewHolder scrap) {
            int viewType = scrap.getItemViewType();
            int before = getRecycledViewCount(viewType);
            super.putRecycledView(scrap);
            if (getRecycledViewCount(viewType) == before) {
                // The pool was full and dropped the holder.
                adapter.release(scrap);
            }
        }

        @Override
        public void clear() {
            for (RecyclerView.ViewHolder holder; (holder = getRecycledView(0)) != null; ) {
                adapter.release(holder);
            }
            super.clear();
        }
    }

    /** Binds the item at {@code position}, creating the row if {@code row} is zero; returns the row. */
    private static native long nativeBind(long handle, long row, View frame, int position);

    private static native void nativeScroll(long handle, int count, int first, int last,
            float offset, boolean scrolling, boolean back, boolean forward);

    private static native void nativeRelease(long handle, long row);
    private static native String nativeStartSwipe(long handle, long row);
    private static native boolean nativeFinishSwipe(long handle, long row);
}
