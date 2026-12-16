package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.Context;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.core.view.WindowCompat;
import androidx.core.widget.NestedScrollView;
import java.lang.ref.WeakReference;
import java.util.Locale;

/** Native Android dialog, bottom-sheet, and context-menu helpers for ui-core. */
public final class ReactiveDialogs {
    private ReactiveDialogs() {}

    public static AlertDialog showAlert(
            Activity activity,
            String title,
            String message,
            String[] labels,
            int[] roles,
            NativeCallback[] callbacks,
            NativeCallback onDismiss) {
        AlertDialog.Builder builder = new AlertDialog.Builder(activity)
                .setTitle(title);

        if (labels.length <= 3) {
            builder.setMessage(message);
            boolean positiveUsed = false;
            boolean negativeUsed = false;
            boolean neutralUsed = false;
            for (int i = 0; i < labels.length; i++) {
                final int index = i;
                int role = roles[i];
                if (role == 1 && !negativeUsed) {
                    negativeUsed = true;
                    builder.setNegativeButton(labels[i], (d, which) -> callbacks[index].invoke());
                } else if (!positiveUsed) {
                    positiveUsed = true;
                    builder.setPositiveButton(labels[i], (d, which) -> callbacks[index].invoke());
                } else if (!negativeUsed) {
                    negativeUsed = true;
                    builder.setNegativeButton(labels[i], (d, which) -> callbacks[index].invoke());
                } else if (!neutralUsed) {
                    neutralUsed = true;
                    builder.setNeutralButton(labels[i], (d, which) -> callbacks[index].invoke());
                }
            }
            AlertDialog dialog = builder.create();
            dialog.setOnDismissListener(d -> onDismiss.invoke());
            dialog.show();
            return dialog;
        }

        // Android's AlertDialog hides setItems when setMessage is also set.
        // Render both message and action buttons in a scrollable content view.
        float density = activity.getResources().getDisplayMetrics().density;
        int padH = Math.round(24 * density);
        int padV = Math.round(12 * density);
        int gap = Math.round(8 * density);
        LinearLayout container = new LinearLayout(activity);
        container.setOrientation(LinearLayout.VERTICAL);
        container.setPadding(padH, padV, padH, padV);
        if (message != null && !message.isEmpty()) {
            TextView msgView = new TextView(activity);
            msgView.setText(message);
            LinearLayout.LayoutParams msgLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
            msgLp.bottomMargin = gap;
            container.addView(msgView, msgLp);
        }
        ScrollView scroll = new ScrollView(activity);
        scroll.addView(container);
        builder.setView(scroll);
        AlertDialog dialog = builder.create();
        for (int i = 0; i < labels.length; i++) {
            final int index = i;
            Button button = new Button(activity);
            button.setText(labels[i]);
            button.setOnClickListener(v -> {
                callbacks[index].invoke();
                dialog.dismiss();
            });
            LinearLayout.LayoutParams btnLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
            btnLp.topMargin = gap;
            container.addView(button, btnLp);
        }
        dialog.setOnDismissListener(d -> onDismiss.invoke());
        dialog.show();
        return dialog;
    }

    /**
     * Kept factory for vertical {@code ScrollView} so R8 preserves
     * {@code NestedScrollView(Context)} and {@code setFillViewport(boolean)}
     * in minified builds without requiring JNI reflection on AndroidX classes.
     */
    public static NestedScrollView createVerticalScrollView(Context context) {
        NestedScrollView view = new NestedScrollView(context);
        view.setFillViewport(true);
        return view;
    }

    public static Dialog showSheet(Activity activity, View content, NativeCallback onDismiss) {
        return showSheet(activity, content, -1f, true, true, onDismiss);
    }

    public static Dialog showSheet(
            Activity activity,
            View content,
            float peekHeightDp,
            boolean startExpanded,
            boolean draggable,
            NativeCallback onDismiss) {
        final WeakReference<View> previousInputFocus =
                new WeakReference<>(activity.getCurrentFocus());
        final WeakReference<View> previousA11yFocus =
                new WeakReference<>(findAccessibilityFocusedView(activity));
        int peekHeightPx = peekHeightDp >= 0f
                ? Math.round(peekHeightDp * activity.getResources().getDisplayMetrics().density)
                : -1;
        Dialog dialog = null;
        if (isMaterialBottomSheetAvailable()) {
            ReactiveSheetContainer materialContainer =
                    new ReactiveSheetContainer(activity, content, false);
            try {
                dialog = MaterialBottomSheetHost.show(
                        activity, materialContainer, peekHeightPx, startExpanded, draggable);
            } catch (Throwable ignored) {
                // Fall back to the platform Dialog when the host Activity uses
                // a theme incompatible with Material BottomSheetDialog.
                materialContainer.removeView(content);
            }
        }
        if (dialog == null) {
            ReactiveSheetContainer fallbackContainer =
                    new ReactiveSheetContainer(activity, content, true);
            dialog = new Dialog(activity);
            dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
            dialog.setContentView(fallbackContainer);
            dialog.setCancelable(true);
            dialog.setCanceledOnTouchOutside(true);
            Window window = dialog.getWindow();
            if (window != null) {
                window.setGravity(Gravity.BOTTOM);
                window.setLayout(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT);
                window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
                WindowCompat.setDecorFitsSystemWindows(window, false);
            }
        }
        dialog.setOnDismissListener(d -> {
            onDismiss.invoke();
            onDismiss.release();
            restoreFocus(previousInputFocus, previousA11yFocus);
        });
        dialog.show();
        return dialog;
    }

    private static boolean isMaterialBottomSheetAvailable() {
        try {
            Class.forName(
                    "com.google.android.material.bottomsheet.BottomSheetDialog",
                    false,
                    ReactiveDialogs.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException | LinkageError ignored) {
            return false;
        }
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
        if (view.isAccessibilityFocused()) {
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

    private static void restoreFocus(
            WeakReference<View> previousInputFocus,
            WeakReference<View> previousA11yFocus) {
        View inputTarget = previousInputFocus.get();
        if (inputTarget != null) {
            inputTarget.post(() -> {
                if (inputTarget.isAttachedToWindow() && inputTarget.isShown()) {
                    inputTarget.requestFocus();
                }
            });
        }
        View a11yTarget = previousA11yFocus.get();
        if (a11yTarget != null) {
            a11yTarget.post(() -> {
                if (a11yTarget.isAttachedToWindow() && a11yTarget.isShown()) {
                    a11yTarget.performAccessibilityAction(
                            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
                }
            });
        }
    }

    public static void attachContextMenu(
            View view,
            String[] labels,
            NativeCallback[] callbacks) {
        view.setLongClickable(true);
        view.setOnLongClickListener(v -> {
            PopupMenu popup = new PopupMenu(v.getContext(), v);
            for (int i = 0; i < labels.length; i++) {
                popup.getMenu().add(0, i, i, labels[i]);
            }
            popup.setOnMenuItemClickListener(item -> {
                int id = item.getItemId();
                if (id >= 0 && id < callbacks.length) {
                    callbacks[id].invoke();
                }
                return true;
            });
            popup.show();
            return true;
        });
    }

    public static void showPopupMenu(
            View anchor,
            String[] labels,
            boolean[] enabled,
            NativeCallback[] callbacks) {
        PopupMenu popup = new PopupMenu(anchor.getContext(), anchor);
        for (int i = 0; i < labels.length; i++) {
            android.view.MenuItem item = popup.getMenu().add(0, i, i, labels[i]);
            if (i < enabled.length) {
                item.setEnabled(enabled[i]);
            }
        }
        popup.setOnMenuItemClickListener(item -> {
            int id = item.getItemId();
            if (id >= 0 && id < callbacks.length) {
                callbacks[id].invoke();
            }
            return true;
        });
        popup.setOnDismissListener(menu -> {
            for (NativeCallback cb : callbacks) {
                cb.release();
            }
        });
        popup.show();
    }

    public static void applyAccessibility(
            View view,
            String label,
            String hint,
            int role,
            boolean hidden) {
        view.setContentDescription(label);
        view.setImportantForAccessibility(hidden
                ? View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                : View.IMPORTANT_FOR_ACCESSIBILITY_AUTO);
        if (hint == null && role < 0) {
            view.setAccessibilityDelegate(null);
            return;
        }
        view.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override
            public void onInitializeAccessibilityNodeInfo(View host, AccessibilityNodeInfo info) {
                super.onInitializeAccessibilityNodeInfo(host, info);
                if (hint != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    info.setHintText(hint);
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    info.setHeading(role == 1);
                }
                if (role == 0) {
                    info.setClassName("android.widget.Button");
                } else if (role == 2) {
                    info.setClassName("android.widget.ImageView");
                } else if (role == 4) {
                    info.setClassName("android.widget.TextView");
                } else if (role == 5) {
                    info.setClassName("android.widget.EditText");
                }
            }
        });
    }

    public static String currentLocale() {
        return Locale.getDefault().toLanguageTag();
    }

    public static boolean isRtl(Activity activity) {
        return activity.getResources().getConfiguration().getLayoutDirection()
                == View.LAYOUT_DIRECTION_RTL;
    }
}
