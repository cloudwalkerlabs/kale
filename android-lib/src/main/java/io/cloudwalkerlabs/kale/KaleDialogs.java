package io.cloudwalkerlabs.kale;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import androidx.core.widget.NestedScrollView;
import java.lang.ref.WeakReference;
import java.util.Collections;
import java.util.Locale;
import java.util.Set;
import java.util.WeakHashMap;

/** Native Android dialog, bottom-sheet, and context-menu helpers for ui-core. */
public final class KaleDialogs {
    private static final int MODE_SYSTEM = -1;
    private static final int MODE_LIGHT = 0;
    private static final int MODE_DARK = 1;

    private static final WeakHashMap<Activity, Integer> COLOR_SCHEME_OVERRIDES = new WeakHashMap<>();
    private static final WeakHashMap<Activity, Drawable> ORIGINAL_WINDOW_BACKGROUNDS =
            new WeakHashMap<>();
    private static final WeakHashMap<Activity, Set<Dialog>> ACTIVE_DIALOGS = new WeakHashMap<>();
    private static final WeakHashMap<Dialog, View> SHEET_CONTAINERS = new WeakHashMap<>();

    private KaleDialogs() {}

    private static int overrideMode(Activity activity) {
        Integer mode = COLOR_SCHEME_OVERRIDES.get(activity);
        return mode != null ? mode : MODE_SYSTEM;
    }

    private static boolean isEffectiveDark(Activity activity, int mode) {
        if (mode == MODE_DARK) {
            return true;
        }
        if (mode == MODE_LIGHT) {
            return false;
        }
        int uiMode = activity.getResources().getConfiguration().uiMode;
        return (uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }

    private static void applySystemBarAppearance(Window window, boolean dark) {
        if (window == null) {
            return;
        }
        WindowInsetsControllerCompat controller =
                WindowCompat.getInsetsController(window, window.getDecorView());
        if (controller != null) {
            controller.setAppearanceLightStatusBars(!dark);
            controller.setAppearanceLightNavigationBars(!dark);
        }
    }

    private static void applySheetSurface(Activity activity, View container, int mode) {
        if (container == null) {
            return;
        }
        if (mode == MODE_SYSTEM) {
            container.setBackground(null);
            return;
        }
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(mode == MODE_DARK ? 0xFF1C1B1F : 0xFFFFFBFE);
        float radius = dp(activity, 16f);
        bg.setCornerRadii(new float[] {radius, radius, radius, radius, 0f, 0f, 0f, 0f});
        container.setBackground(bg);
    }

    private static void trackDialog(Activity activity, Dialog dialog, View sheetContainer) {
        Set<Dialog> dialogs = ACTIVE_DIALOGS.get(activity);
        if (dialogs == null) {
            dialogs = Collections.newSetFromMap(new WeakHashMap<>());
            ACTIVE_DIALOGS.put(activity, dialogs);
        }
        dialogs.add(dialog);
        if (sheetContainer != null) {
            SHEET_CONTAINERS.put(dialog, sheetContainer);
        }
    }

    private static void untrackDialog(Activity activity, Dialog dialog) {
        Set<Dialog> dialogs = ACTIVE_DIALOGS.get(activity);
        if (dialogs != null) {
            dialogs.remove(dialog);
        }
        SHEET_CONTAINERS.remove(dialog);
    }

    /**
     * Overrides window/system-bar and dialog night-mode styling live without
     * restarting the activity. {@code mode}: {@code -1} = follow system,
     * {@code 0} = light, {@code 1} = dark.
     */
    public static void setWindowColorSchemeOverride(Activity activity, int mode) {
        if (mode == MODE_SYSTEM) {
            COLOR_SCHEME_OVERRIDES.remove(activity);
        } else {
            COLOR_SCHEME_OVERRIDES.put(activity, mode);
        }
        boolean dark = isEffectiveDark(activity, mode);
        Window window = activity.getWindow();
        if (window != null) {
            applySystemBarAppearance(window, dark);
            View decor = window.getDecorView();
            if (mode == MODE_SYSTEM) {
                if (ORIGINAL_WINDOW_BACKGROUNDS.containsKey(activity)) {
                    Drawable original = ORIGINAL_WINDOW_BACKGROUNDS.remove(activity);
                    window.setBackgroundDrawable(original);
                }
            } else {
                if (!ORIGINAL_WINDOW_BACKGROUNDS.containsKey(activity)) {
                    ORIGINAL_WINDOW_BACKGROUNDS.put(activity, decor != null ? decor.getBackground() : null);
                }
                window.setBackgroundDrawable(new ColorDrawable(dark ? 0xFF121212 : 0xFFFFFFFF));
            }
        }
        Set<Dialog> dialogs = ACTIVE_DIALOGS.get(activity);
        if (dialogs != null) {
            for (Dialog dialog : dialogs) {
                if (dialog != null && dialog.isShowing()) {
                    applySystemBarAppearance(dialog.getWindow(), dark);
                    View sheetContainer = SHEET_CONTAINERS.get(dialog);
                    if (sheetContainer != null) {
                        applySheetSurface(activity, sheetContainer, mode);
                    }
                }
            }
        }
    }

    public static AlertDialog showAlert(
            Activity activity,
            String title,
            String message,
            String[] labels,
            int[] roles,
            NativeCallback[] callbacks,
            NativeCallback onDismiss) {
        int mode = overrideMode(activity);
        boolean dark = isEffectiveDark(activity, mode);
        AlertDialog.Builder builder = mode == MODE_DARK
                ? new AlertDialog.Builder(activity, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                : mode == MODE_LIGHT
                        ? new AlertDialog.Builder(
                                activity, android.R.style.Theme_DeviceDefault_Light_Dialog_Alert)
                        : new AlertDialog.Builder(activity);
        builder.setTitle(title);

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
            trackDialog(activity, dialog, null);
            dialog.setOnDismissListener(d -> {
                untrackDialog(activity, dialog);
                onDismiss.invoke();
            });
            dialog.show();
            applySystemBarAppearance(dialog.getWindow(), dark);
            return dialog;
        }

        // Android's AlertDialog hides setItems when setMessage is also set.
        // Render both message and action buttons in a scrollable content view.
        float density = activity.getResources().getDisplayMetrics().density;
        int padH = Math.round(24 * density);
        int padV = Math.round(12 * density);
        int gap = Math.round(8 * density);
        Context alertContext = builder.getContext();
        LinearLayout container = new LinearLayout(alertContext);
        container.setOrientation(LinearLayout.VERTICAL);
        container.setPadding(padH, padV, padH, padV);
        if (message != null && !message.isEmpty()) {
            TextView msgView = new TextView(alertContext);
            msgView.setText(message);
            LinearLayout.LayoutParams msgLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
            msgLp.bottomMargin = gap;
            container.addView(msgView, msgLp);
        }
        ScrollView scroll = new ScrollView(alertContext);
        scroll.addView(container);
        builder.setView(scroll);
        AlertDialog dialog = builder.create();
        for (int i = 0; i < labels.length; i++) {
            final int index = i;
            Button button = new Button(alertContext);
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
        trackDialog(activity, dialog, null);
        dialog.setOnDismissListener(d -> {
            untrackDialog(activity, dialog);
            onDismiss.invoke();
        });
        dialog.show();
        applySystemBarAppearance(dialog.getWindow(), dark);
        return dialog;
    }

    /**
     * Kept factory for vertical {@code ScrollView} so R8 preserves
     * {@code NestedScrollView(Context)} and {@code setFillViewport(boolean)}
     * in minified builds without requiring JNI reflection on AndroidX classes.
     */
    public static View createVerticalScrollView(Context context) {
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
        int mode = overrideMode(activity);
        boolean dark = isEffectiveDark(activity, mode);
        Dialog dialog = null;
        View sheetContainer = null;
        if (isMaterialBottomSheetAvailable()) {
            KaleSheetContainer materialContainer =
                    new KaleSheetContainer(activity, content, false);
            try {
                dialog = MaterialBottomSheetHost.show(
                        activity, materialContainer, peekHeightPx, startExpanded, draggable);
                sheetContainer = materialContainer;
            } catch (Throwable ignored) {
                // Fall back to the platform Dialog when the host Activity uses
                // a theme incompatible with Material BottomSheetDialog.
                materialContainer.removeView(content);
            }
        }
        if (dialog == null) {
            KaleSheetContainer fallbackContainer =
                    new KaleSheetContainer(activity, content, true);
            dialog = mode == MODE_DARK
                    ? new Dialog(activity, android.R.style.Theme_DeviceDefault_Dialog)
                    : mode == MODE_LIGHT
                            ? new Dialog(activity, android.R.style.Theme_DeviceDefault_Light_Dialog)
                            : new Dialog(activity);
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
            sheetContainer = fallbackContainer;
        }
        if (mode != MODE_SYSTEM) {
            applySheetSurface(activity, sheetContainer, mode);
        }
        final Dialog tracked = dialog;
        trackDialog(activity, tracked, sheetContainer);
        dialog.setOnDismissListener(d -> {
            untrackDialog(activity, tracked);
            onDismiss.invoke();
            onDismiss.release();
            restoreFocus(previousInputFocus, previousA11yFocus);
        });
        dialog.show();
        applySystemBarAppearance(dialog.getWindow(), dark);
        return dialog;
    }

    private static boolean isMaterialBottomSheetAvailable() {
        try {
            Class.forName(
                    "com.google.android.material.bottomsheet.BottomSheetDialog",
                    false,
                    KaleDialogs.class.getClassLoader());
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

    private static final Handler MAIN_HANDLER = new Handler(Looper.getMainLooper());

    public static final class ToastHandle {
        private final ViewGroup parent;
        private final View banner;
        private final Runnable timeout;
        private final NativeCallback onAction;
        private final NativeCallback onDismiss;
        private boolean dismissed;

        ToastHandle(
                ViewGroup parent,
                View banner,
                Runnable timeout,
                NativeCallback onAction,
                NativeCallback onDismiss) {
            this.parent = parent;
            this.banner = banner;
            this.timeout = timeout;
            this.onAction = onAction;
            this.onDismiss = onDismiss;
        }

        public void dismiss() {
            if (dismissed) {
                return;
            }
            dismissed = true;
            MAIN_HANDLER.removeCallbacks(timeout);
            parent.removeView(banner);
            if (onAction != null) {
                onAction.release();
            }
            if (onDismiss != null) {
                onDismiss.release();
            }
        }
    }

    private static int dp(Context context, float value) {
        return Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP, value, context.getResources().getDisplayMetrics()));
    }

    public static ToastHandle showToast(
            Activity activity,
            String message,
            String actionLabel,
            long durationMs,
            NativeCallback onAction,
            NativeCallback onDismiss) {
        ViewGroup content = activity.findViewById(android.R.id.content);
        if (content == null) {
            if (onAction != null) {
                onAction.release();
            }
            if (onDismiss != null) {
                onDismiss.release();
            }
            return null;
        }

        LinearLayout banner = new LinearLayout(activity);
        banner.setOrientation(LinearLayout.HORIZONTAL);
        banner.setGravity(Gravity.CENTER_VERTICAL);
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(0xF01F1F1F);
        bg.setCornerRadius(dp(activity, 10f));
        banner.setBackground(bg);
        banner.setElevation(dp(activity, 6f));
        int hPad = dp(activity, 16f);
        int vPad = dp(activity, 10f);
        banner.setPadding(hPad, vPad, actionLabel != null ? dp(activity, 8f) : hPad, vPad);

        TextView label = new TextView(activity);
        label.setText(message);
        label.setTextColor(Color.WHITE);
        label.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f);
        LinearLayout.LayoutParams labelParams = new LinearLayout.LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        banner.addView(label, labelParams);

        if (actionLabel != null && onAction != null) {
            Button button = new Button(activity);
            button.setText(actionLabel);
            button.setAllCaps(false);
            button.setTextColor(0xFF64B5F6);
            button.setBackgroundColor(Color.TRANSPARENT);
            button.setMinWidth(0);
            button.setMinimumWidth(0);
            button.setPadding(dp(activity, 12f), dp(activity, 4f), dp(activity, 12f), dp(activity, 4f));
            button.setOnClickListener(v -> onAction.run());
            banner.addView(button, new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        }

        FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL);
        int margin = dp(activity, 20f);
        params.setMargins(margin, margin, margin, margin + dp(activity, 12f));
        content.addView(banner, params);

        Runnable timeout = () -> {
            if (onDismiss != null) {
                onDismiss.run();
            }
        };
        MAIN_HANDLER.postDelayed(timeout, Math.max(durationMs, 50L));
        return new ToastHandle(content, banner, timeout, onAction, onDismiss);
    }
}
