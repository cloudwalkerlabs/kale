# Classes and members are looked up from Rust through JNI.
-keep class io.cloudwalkerlabs.reactive.** { *; }

# Cached JNI bindings in ui-core resolve RecyclerView$Adapter and these
# notify methods by name during JNI_OnLoad.
-keep class androidx.recyclerview.widget.RecyclerView$Adapter {
    public void notifyItemMoved(int, int);
    public void notifyItemRangeInserted(int, int);
    public void notifyItemRangeRemoved(int, int);
}

# Keep Material BottomSheetDialog / BottomSheetBehavior members accessed via
# reflection in MaterialBottomSheetHost only when Material Components is on
# the app classpath.
-if class com.google.android.material.bottomsheet.BottomSheetDialog
-keep class com.google.android.material.bottomsheet.BottomSheetDialog {
    public <init>(android.content.Context);
    public com.google.android.material.bottomsheet.BottomSheetBehavior getBehavior();
    public void setDismissWithAnimation(boolean);
}
-if class com.google.android.material.bottomsheet.BottomSheetBehavior
-keep class com.google.android.material.bottomsheet.BottomSheetBehavior {
    public void setFitToContents(boolean);
    public void setDraggable(boolean);
    public void setPeekHeight(int);
    public void setSkipCollapsed(boolean);
    public void setState(int);
}
