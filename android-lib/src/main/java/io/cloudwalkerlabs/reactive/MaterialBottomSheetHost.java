package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import androidx.core.view.WindowCompat;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;

/**
 * Optional Material Components {@code BottomSheetDialog} host for Reactive
 * {@code Sheet}. Uses reflection so minified apps depending only on
 * {@code android-lib} (without Material Components on the classpath) do not
 * reference missing Material classes at R8 shrink time.
 */
final class MaterialBottomSheetHost {
    private static final String DIALOG_CLASS =
            "com.google.android.material.bottomsheet.BottomSheetDialog";
    private static final int STATE_EXPANDED = 3;
    private static final int STATE_COLLAPSED = 4;

    private MaterialBottomSheetHost() {}

    static Dialog show(
            Activity activity,
            View container,
            int peekHeightPx,
            boolean startExpanded,
            boolean draggable) throws Exception {
        Class<?> dialogClass = Class.forName(
                DIALOG_CLASS,
                true,
                MaterialBottomSheetHost.class.getClassLoader());
        Constructor<?> ctor = dialogClass.getConstructor(Context.class);
        Dialog dialog = (Dialog) ctor.newInstance(activity);
        dialog.setContentView(container);
        dialog.setCancelable(true);
        dialog.setCanceledOnTouchOutside(true);

        Method setDismissWithAnimation =
                dialogClass.getMethod("setDismissWithAnimation", boolean.class);
        setDismissWithAnimation.invoke(dialog, true);

        Method getBehavior = dialogClass.getMethod("getBehavior");
        Object behavior = getBehavior.invoke(dialog);
        if (behavior != null) {
            Class<?> behaviorClass = behavior.getClass();
            behaviorClass.getMethod("setFitToContents", boolean.class).invoke(behavior, true);
            behaviorClass.getMethod("setDraggable", boolean.class).invoke(behavior, draggable);
            if (peekHeightPx >= 0 && draggable) {
                behaviorClass.getMethod("setPeekHeight", int.class).invoke(behavior, peekHeightPx);
                behaviorClass.getMethod("setSkipCollapsed", boolean.class).invoke(behavior, false);
                behaviorClass.getMethod("setState", int.class).invoke(
                        behavior,
                        startExpanded ? STATE_EXPANDED : STATE_COLLAPSED);
            } else {
                behaviorClass.getMethod("setSkipCollapsed", boolean.class).invoke(behavior, true);
                behaviorClass.getMethod("setState", int.class).invoke(behavior, STATE_EXPANDED);
            }
        }

        Window window = dialog.getWindow();
        if (window != null) {
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
            WindowCompat.setDecorFitsSystemWindows(window, false);
        }
        return dialog;
    }
}
