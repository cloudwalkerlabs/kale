package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.app.Dialog;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.widget.FrameLayout;
import androidx.core.view.WindowCompat;
import com.google.android.material.bottomsheet.BottomSheetBehavior;
import com.google.android.material.bottomsheet.BottomSheetDialog;

/**
 * Optional Material Components {@link BottomSheetDialog} host for Reactive
 * {@code Sheet}. Loaded lazily by {@link ReactiveDialogs} only when Material
 * Components is present on the runtime classpath.
 */
final class MaterialBottomSheetHost {
    private MaterialBottomSheetHost() {}

    static Dialog show(
            Activity activity,
            View container,
            int peekHeightPx,
            boolean startExpanded,
            boolean draggable) {
        BottomSheetDialog dialog = new BottomSheetDialog(activity);
        dialog.setContentView(container);
        dialog.setCancelable(true);
        dialog.setCanceledOnTouchOutside(true);
        dialog.setDismissWithAnimation(true);

        BottomSheetBehavior<FrameLayout> behavior = dialog.getBehavior();
        behavior.setFitToContents(true);
        behavior.setDraggable(draggable);
        if (peekHeightPx >= 0) {
            behavior.setPeekHeight(peekHeightPx);
            behavior.setSkipCollapsed(false);
            behavior.setState(startExpanded
                    ? BottomSheetBehavior.STATE_EXPANDED
                    : BottomSheetBehavior.STATE_COLLAPSED);
        } else {
            behavior.setSkipCollapsed(true);
            behavior.setState(BottomSheetBehavior.STATE_EXPANDED);
        }

        Window window = dialog.getWindow();
        if (window != null) {
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
            WindowCompat.setDecorFitsSystemWindows(window, false);
        }
        return dialog;
    }
}
