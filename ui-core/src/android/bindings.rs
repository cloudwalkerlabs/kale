//! Typed JNI bindings for Android framework, AndroidX, and `android-lib`
//! classes, backed by `kale-jni` weak class references and cached member IDs.
//!
//! Verify every declaration against `android.jar`, `android-lib-release.aar`,
//! and `recyclerview-*.aar` with `ui-core/tools/verify_android_bindings.py`.

use kale_jni::declare_java_access;

declare_java_access! {
    class android.view.View {
        public void forceLayout();
        public int getMeasuredHeight();
        public int getMeasuredWidth();
        public void layout(int l, int t, int r, int b);
        public void measure(int widthMeasureSpec, int heightMeasureSpec);
        public void requestLayout();
        public void invalidate();
        public boolean isShown();
        public boolean hasFocus();
        public int getVisibility();
        public void setVisibility(int visibility);
        public void setEnabled(boolean enabled);
        public void setSelected(boolean selected);
        public void setAlpha(float alpha);
        public android.view.ViewParent getParent();
        public boolean post(java.lang.Runnable action);
        public boolean removeCallbacks(java.lang.Runnable action);
    }
}

declare_java_access! {
    class android.view.ViewGroup {
        public void addView(android.view.View child);
        public void addView(android.view.View child, int index) as addViewAt;
        public void removeView(android.view.View view);
        public int indexOfChild(android.view.View child);
    }
}

declare_java_access! {
    class androidx.recyclerview.widget.RecyclerView {
        public boolean isComputingLayout();
    }
}

declare_java_access! {
    class androidx.recyclerview.widget.RecyclerView$Adapter as RecyclerViewAdapter {
        public void notifyItemMoved(int fromPosition, int toPosition);
        public void notifyItemRangeInserted(int positionStart, int itemCount);
        public void notifyItemRangeRemoved(int positionStart, int itemCount);
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleActivity {
        public void enableKaleBackHandler();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleLayout {
        public new(android.content.Context context);
        public long nativeHandle;
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.NativeCallback {
        public new(long handle);
        public void release();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleListAdapter {
        public new(boolean horizontal);
        public long nativeHandle;
        public int itemCount;
        public boolean reportScroll;
        public androidx.recyclerview.widget.RecyclerView createView(android.content.Context context);
        public void attachRow(android.view.View frame, android.view.View row);
        public void notifyContentChanged(int index, int count);
        public boolean isAtStart();
        public void pinToStart();
        public void scrollTo(int position, int align, boolean animated, float offset);
        public void setSwipeEnabled(boolean enabled);
        public void scheduleScrollReport();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleWindowLayout {
        public new(android.content.Context context);
        public void connect(long handle, boolean edgeToEdge);
        public void connectPage(long handle, boolean edgeToEdge);
        public void observeInput();
        public void disconnect();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleEditText {
        public new(android.content.Context context, long handle);
        public void release();
        public void beginAppEdits();
        public void applyEdit(int start, int end, String text);
        public void applySelection(int start, int end);
        public void setInputSingleLine(int action);
        public void setSecureInput();
        public void setRevealed(boolean revealed);
        public void setInputHint(int hint);
        public void setInputAccess(boolean enabled, boolean readOnly);
        public void setInputFocused(boolean focused);
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleCanvasView {
        public new(android.content.Context context);
        public long nativeHandle;
        public void replay(android.graphics.Canvas canvas, int[] ints, float[] floats);
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleDialogs {
        public static String currentLocale();
        public static boolean isRtl(android.app.Activity activity);
        public static void setWindowColorSchemeOverride(android.app.Activity activity, int mode);
        public static void applyAccessibility(
            android.view.View view,
            String label,
            String hint,
            int role,
            boolean hidden
        );
        public static android.view.View createVerticalScrollView(android.content.Context context);
        public static android.app.AlertDialog showAlert(
            android.app.Activity activity,
            String title,
            String message,
            String[] labels,
            int[] roles,
            io.cloudwalkerlabs.kale.NativeCallback[] callbacks,
            io.cloudwalkerlabs.kale.NativeCallback onDismiss
        );
        public static android.app.Dialog showSheet(
            android.app.Activity activity,
            android.view.View content,
            float peekHeightDp,
            boolean startExpanded,
            boolean draggable,
            io.cloudwalkerlabs.kale.NativeCallback onDismiss
        );
        public static void attachContextMenu(
            android.view.View view,
            String[] labels,
            io.cloudwalkerlabs.kale.NativeCallback[] callbacks
        );
        public static void showPopupMenu(
            android.view.View anchor,
            String[] labels,
            boolean[] enabled,
            io.cloudwalkerlabs.kale.NativeCallback[] callbacks
        );
        public static io.cloudwalkerlabs.kale.KaleDialogs$ToastHandle showToast(
            android.app.Activity activity,
            String message,
            String actionLabel,
            long durationMs,
            io.cloudwalkerlabs.kale.NativeCallback onAction,
            io.cloudwalkerlabs.kale.NativeCallback onDismiss
        );
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleDialogs$ToastHandle as ToastHandle {
        public void dismiss();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleDrawerLayout {
        public static io.cloudwalkerlabs.kale.KaleDrawerLayout create(
            android.app.Activity activity,
            android.view.View content,
            android.view.View drawer,
            float drawerWidthDp,
            io.cloudwalkerlabs.kale.NativeCallback onOpened,
            io.cloudwalkerlabs.kale.NativeCallback onClosed
        );
        public void setDrawerOpen(boolean open);
        public boolean isOpen();
        public void release();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleFilePicker {
        public new(android.app.Activity activity);
        public String launch(
            android.app.Activity activity,
            io.cloudwalkerlabs.kale.NativeCallback completion
        );
        public void abandon();
        public String error();
        public io.cloudwalkerlabs.kale.KaleFilePicker$Document document();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleFilePicker$Document as FilePickerDocument {
        public String displayName();
        public io.cloudwalkerlabs.kale.KaleFilePicker$OpenDocument open();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleFilePicker$OpenDocument as FilePickerOpenDocument {
        public int fd();
        public String checkError();
        public void close();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleActivityResult {
        public new();
        public String launch(
            android.app.Activity activity,
            android.content.Intent intent,
            io.cloudwalkerlabs.kale.NativeCallback completion
        );
        public void abandon();
        public int resultCode();
        public android.content.Intent data();
        public String error();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleInterApp {
        public static android.app.Activity activeActivity();
        public static int openUrl(String url);
        public static String share(String title, String text);
        public static void finishWithResult(
            android.app.Activity activity,
            int resultCode,
            android.content.Intent data
        );
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleNotifications {
        public static int permission();
        public static boolean request();
        public static void post(String id, String title, String body);
        public static void withdraw(String id);
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KalePermissions {
        public static int check(android.app.Activity activity, String permission);
        public static int launch(
            android.app.Activity activity,
            String permission,
            io.cloudwalkerlabs.kale.NativeCallback callback
        );
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KalePicker {
        public new(android.content.Context context);
        public void setCallback(io.cloudwalkerlabs.kale.NativeCallback callback);
        public void setOptions(String[] options);
        public void setSelectedIndex(int index);
        public int getSelectedIndex();
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KalePressable {
        public new(android.content.Context context);
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleTabView {
        public new(android.content.Context context);
        public void addTab(
            String title,
            android.view.View page,
            io.cloudwalkerlabs.kale.NativeCallback callback
        );
        public void applyColorSchemeOverride(int mode);
        public void selectTab(int selected);
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleStatusLabel {
        public new(android.content.Context context);
        public void setStatusText(java.lang.CharSequence text);
    }
}

declare_java_access! {
    class io.cloudwalkerlabs.kale.KaleRichLabel {
        public new(android.content.Context context);
        public void setRichText(java.lang.CharSequence text, int[] runs);
    }
}
