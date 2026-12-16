package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ScrollView;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.widget.NestedScrollView;
import androidx.recyclerview.widget.RecyclerView;

/**
 * Hosts a Reactive {@code Sheet} subtree inside an Android dialog or Material
 * {@code BottomSheetDialog}.
 *
 * <p>Measures the sheet body against the available viewport height (accounting
 * for top system bars and bottom navigation/IME insets) so flex-growing
 * scrollable bodies expand naturally up to the viewport cap instead of
 * collapsing to zero height under {@code WRAP_CONTENT}.
 */
final class ReactiveSheetContainer extends FrameLayout {
    private final Activity activity;
    private final boolean applySystemBarPadding;
    private int insetTop;
    private int viewportBottomInset;
    private int padLeft;
    private int padBottom;
    private int padRight;

    ReactiveSheetContainer(Activity activity, View content, boolean applySystemBarPadding) {
        super(activity);
        this.activity = activity;
        this.applySystemBarPadding = applySystemBarPadding;
        addView(content, new LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));

        ViewCompat.setOnApplyWindowInsetsListener(this, (view, insets) -> {
            Insets bars = insets.getInsets(
                    WindowInsetsCompat.Type.systemBars()
                            | WindowInsetsCompat.Type.displayCutout());
            Insets ime = insets.getInsets(WindowInsetsCompat.Type.ime());
            int top = bars.top;
            int totalBottom = Math.max(bars.bottom, ime.bottom);
            // Material 3's BottomSheetBehavior already applies left/right system-bar
            // margins and bottom system-window padding on the outer sheet container
            // (and on pre-API 30 with adjustResize, that outer padding can already
            // include the IME height). Subtract the outer host's applied bottom
            // padding so neither system-bar nor IME insets are reserved twice.
            int left = applySystemBarPadding ? bars.left : 0;
            int right = applySystemBarPadding ? bars.right : 0;
            int outerBottom = 0;
            if (!applySystemBarPadding && getParent() instanceof View parent) {
                outerBottom = parent.getPaddingBottom();
            }
            int bottom = applySystemBarPadding
                    ? totalBottom
                    : Math.max(0, totalBottom - Math.max(bars.bottom, outerBottom));
            int reservedBottom = Math.max(totalBottom, outerBottom);
            if (top != insetTop
                    || reservedBottom != viewportBottomInset
                    || left != padLeft
                    || bottom != padBottom
                    || right != padRight) {
                insetTop = top;
                viewportBottomInset = reservedBottom;
                padLeft = left;
                padBottom = bottom;
                padRight = right;
                setPadding(left, 0, right, bottom);
                requestLayout();
            }
            return insets;
        });
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        ViewCompat.requestApplyInsets(this);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        float density = getResources().getDisplayMetrics().density;
        int widthMode = MeasureSpec.getMode(widthMeasureSpec);
        int width = widthMode == MeasureSpec.UNSPECIFIED
                ? getResources().getDisplayMetrics().widthPixels
                : MeasureSpec.getSize(widthMeasureSpec);

        int windowHeight = 0;
        if (activity.getWindow() != null && activity.getWindow().getDecorView() != null) {
            windowHeight = activity.getWindow().getDecorView().getHeight();
        }
        if (windowHeight <= 0) {
            windowHeight = getResources().getDisplayMetrics().heightPixels;
        }

        int topMargin = Math.max(insetTop, Math.round(24 * density));
        int bottomReserve = Math.max(getPaddingBottom(), viewportBottomInset);
        int viewportCap = Math.max(0, windowHeight - topMargin - getPaddingTop() - bottomReserve);
        int maxContentHeight = viewportCap;
        if (MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.UNSPECIFIED) {
            int specCap = Math.max(
                    0,
                    MeasureSpec.getSize(heightMeasureSpec) - getPaddingTop() - getPaddingBottom());
            maxContentHeight = Math.min(maxContentHeight, specCap);
        }

        int contentWidth = Math.max(0, width - getPaddingLeft() - getPaddingRight());
        if (getChildCount() == 0) {
            setMeasuredDimension(width, getPaddingTop() + getPaddingBottom());
            return;
        }

        View child = getChildAt(0);
        int childWidthSpec = MeasureSpec.makeMeasureSpec(contentWidth, MeasureSpec.EXACTLY);
        int childAtMostHeightSpec = MeasureSpec.makeMeasureSpec(maxContentHeight, MeasureSpec.AT_MOST);
        child.measure(childWidthSpec, childAtMostHeightSpec);

        int measuredHeight = child.getMeasuredHeight();
        int collapsedScrollHeight = collapsedScrollContentHeight(child, contentWidth, maxContentHeight);
        if (collapsedScrollHeight > 0) {
            int targetHeight = Math.min(measuredHeight + collapsedScrollHeight, maxContentHeight);
            if (targetHeight > measuredHeight) {
                child.measure(
                        childWidthSpec,
                        MeasureSpec.makeMeasureSpec(targetHeight, MeasureSpec.EXACTLY));
                measuredHeight = targetHeight;
            }
        }

        int totalHeight = Math.min(measuredHeight, maxContentHeight)
                + getPaddingTop() + getPaddingBottom();
        setMeasuredDimension(width, totalHeight);
    }

    /**
     * When a sheet body places a flex-growing {@code ScrollView},
     * {@code NestedScrollView}, or {@code RecyclerView} with {@code flex_basis: 0}
     * inside an auto-height container, the initial {@code AT_MOST} pass measures
     * that scrollable view to 0 height. Measure its inner content so the sheet can
     * size naturally up to {@code maxHeight} and scroll beyond it.
     */
    private static int collapsedScrollContentHeight(View view, int availableWidth, int maxHeight) {
        if (view.getVisibility() == View.GONE || maxHeight <= 0) {
            return 0;
        }
        if (view instanceof ScrollView || view instanceof NestedScrollView) {
            if (view.getMeasuredHeight() == 0) {
                ViewGroup group = (ViewGroup) view;
                if (group.getChildCount() > 0) {
                    View inner = group.getChildAt(0);
                    int innerWidth = view.getMeasuredWidth() > 0
                            ? Math.max(0, view.getMeasuredWidth() - view.getPaddingLeft() - view.getPaddingRight())
                            : availableWidth;
                    inner.measure(
                            MeasureSpec.makeMeasureSpec(innerWidth, MeasureSpec.EXACTLY),
                            MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED));
                    return Math.min(
                            inner.getMeasuredHeight() + view.getPaddingTop() + view.getPaddingBottom(),
                            maxHeight);
                }
            }
            return 0;
        }
        if (view instanceof RecyclerView) {
            return view.getMeasuredHeight() == 0 ? maxHeight : 0;
        }
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            int total = 0;
            int childWidth = view.getMeasuredWidth() > 0
                    ? Math.max(0, view.getMeasuredWidth() - view.getPaddingLeft() - view.getPaddingRight())
                    : availableWidth;
            for (int i = 0; i < group.getChildCount(); i++) {
                total += collapsedScrollContentHeight(group.getChildAt(i), childWidth, maxHeight);
                if (total >= maxHeight) {
                    return maxHeight;
                }
            }
            return total;
        }
        return 0;
    }
}
