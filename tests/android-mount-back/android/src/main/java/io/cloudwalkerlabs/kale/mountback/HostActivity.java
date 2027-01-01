package io.cloudwalkerlabs.kale.mountback;

import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Build;
import android.os.Bundle;
import android.util.TypedValue;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.activity.ComponentActivity;
import androidx.activity.OnBackPressedCallback;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;

/**
 * Existing Android {@link ComponentActivity} (not {@code KaleActivity}) hosting
 * two independent Kale screens mounted via {@code kale::platform::android::mount_view}.
 *
 * <p>Demonstrates connecting {@link androidx.activity.OnBackPressedDispatcher}
 * to a specific {@code MountedView} without recursive callback dispatch.
 */
public final class HostActivity extends ComponentActivity {
    static {
        System.loadLibrary("kale_android_mount_back_fixture");
    }

    private enum ActiveMount {
        PRIMARY,
        SECONDARY,
    }

    private ActiveMount activeMount = ActiveMount.PRIMARY;
    private long primaryHandle = 0;
    private long secondaryHandle = 0;

    private boolean dispatchingKaleBack = false;
    private int recursiveDispatchCount = 0;
    private int hostFallbackCount = 0;

    private TextView hostStatusView;
    private FrameLayout primaryContainer;
    private FrameLayout secondaryContainer;

    /**
     * Lower-priority host callback registered before {@link #kaleBackCallback}.
     * Receives Back whenever the active Kale mount declines (or is unmounted),
     * proving non-recursive fallback through {@code OnBackPressedDispatcher}.
     */
    private final OnBackPressedCallback hostFallbackCallback = new OnBackPressedCallback(true) {
        @Override
        public void handleOnBackPressed() {
            hostFallbackCount++;
            updateHostStatus();
        }
    };

    /**
     * Higher-priority callback offering Back to the active mounted Kale screen.
     * Temporarily disables itself before delegating to the dispatcher on an
     * unhandled result so it never recursively re-enters itself.
     */
    private final OnBackPressedCallback kaleBackCallback = new OnBackPressedCallback(true) {
        @Override
        public void handleOnBackPressed() {
            if (dispatchingKaleBack) {
                recursiveDispatchCount++;
                updateHostStatus();
                return;
            }
            long handle = activeHandle();
            if (handle != 0 && nativeDispatchBack(handle)) {
                updateHostStatus();
                return;
            }
            dispatchingKaleBack = true;
            setEnabled(false);
            try {
                getOnBackPressedDispatcher().onBackPressed();
            } finally {
                dispatchingKaleBack = false;
                setEnabled(true);
            }
            updateHostStatus();
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(true);
            setTurnScreenOn(true);
        }
        nativeResetCounters();

        // Register fallback first, Kale forwarding callback second (LIFO).
        getOnBackPressedDispatcher().addCallback(this, hostFallbackCallback);
        getOnBackPressedDispatcher().addCallback(this, kaleBackCallback);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.parseColor("#F4F6F8"));
        ViewCompat.setOnApplyWindowInsetsListener(root, (view, insets) -> {
            Insets bars = insets.getInsets(
                    WindowInsetsCompat.Type.systemBars()
                            | WindowInsetsCompat.Type.displayCutout());
            int pad = dp(12);
            view.setPadding(bars.left + pad, bars.top + pad, bars.right + pad, bars.bottom + pad);
            return insets;
        });

        TextView title = new TextView(this);
        title.setText("Existing Android Host (ComponentActivity)");
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 17);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setTextColor(Color.parseColor("#111827"));
        root.addView(title);

        hostStatusView = new TextView(this);
        hostStatusView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        hostStatusView.setTextColor(Color.parseColor("#1F2937"));
        hostStatusView.setPadding(0, dp(4), 0, dp(6));
        root.addView(hostStatusView);

        LinearLayout row1 = new LinearLayout(this);
        row1.setOrientation(LinearLayout.HORIZONTAL);
        row1.addView(makeHostButton("Target Primary", () -> {
            activeMount = ActiveMount.PRIMARY;
            updateHostStatus();
        }));
        row1.addView(makeHostButton("Target Secondary", () -> {
            activeMount = ActiveMount.SECONDARY;
            updateHostStatus();
        }));
        root.addView(row1);

        LinearLayout row2 = new LinearLayout(this);
        row2.setOrientation(LinearLayout.HORIZONTAL);
        row2.addView(makeHostButton("Unmount Primary", this::unmountPrimary));
        row2.addView(makeHostButton("Remount Primary", this::remountPrimary));
        root.addView(row2);

        LinearLayout row3 = new LinearLayout(this);
        row3.setOrientation(LinearLayout.HORIZONTAL);
        row3.addView(makeHostButton("Unmount Secondary", this::unmountSecondary));
        row3.addView(makeHostButton("Remount Secondary", this::remountSecondary));
        root.addView(row3);

        root.addView(makeSectionHeader("Mount 1 · Primary (Drawer + NavigationStack + Nested Show)"));
        primaryContainer = new FrameLayout(this);
        primaryContainer.setBackgroundColor(Color.WHITE);
        LinearLayout.LayoutParams primaryLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1.5f);
        primaryLp.setMargins(0, dp(4), 0, dp(8));
        root.addView(primaryContainer, primaryLp);

        root.addView(makeSectionHeader("Mount 2 · Secondary (Independent Scoped Back)"));
        secondaryContainer = new FrameLayout(this);
        secondaryContainer.setBackgroundColor(Color.WHITE);
        LinearLayout.LayoutParams secondaryLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 0.9f);
        secondaryLp.setMargins(0, dp(4), 0, 0);
        root.addView(secondaryContainer, secondaryLp);

        setContentView(root);

        mountPrimary();
        mountSecondary();
        updateHostStatus();
    }

    @Override
    protected void onDestroy() {
        unmountPrimary();
        unmountSecondary();
        super.onDestroy();
    }

    private long activeHandle() {
        return activeMount == ActiveMount.PRIMARY ? primaryHandle : secondaryHandle;
    }

    private void mountPrimary() {
        if (primaryHandle == 0) {
            primaryHandle = nativeMountPrimary(primaryContainer);
        }
        updateHostStatus();
    }

    private void unmountPrimary() {
        if (primaryHandle != 0) {
            long handle = primaryHandle;
            primaryHandle = 0;
            nativeUnmount(handle);
        }
        updateHostStatus();
    }

    private void remountPrimary() {
        unmountPrimary();
        mountPrimary();
    }

    private void mountSecondary() {
        if (secondaryHandle == 0) {
            secondaryHandle = nativeMountSecondary(secondaryContainer);
        }
        updateHostStatus();
    }

    private void unmountSecondary() {
        if (secondaryHandle != 0) {
            long handle = secondaryHandle;
            secondaryHandle = 0;
            nativeUnmount(handle);
        }
        updateHostStatus();
    }

    private void remountSecondary() {
        unmountSecondary();
        mountSecondary();
    }

    private void updateHostStatus() {
        String target = activeMount == ActiveMount.PRIMARY ? "Primary" : "Secondary";
        int pDrops = nativePrimaryDropCount();
        int sDrops = nativeSecondaryDropCount();
        int pProbes = nativePrimaryProbeCount();
        hostStatusView.setText(
                "Host: target=" + target
                        + " | fallback=" + hostFallbackCount
                        + " | recurse=" + recursiveDispatchCount
                        + " | drops=" + pDrops + "/" + sDrops
                        + " | probes=" + pProbes);
    }

    private TextView makeSectionHeader(String text) {
        TextView header = new TextView(this);
        header.setText(text);
        header.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        header.setTypeface(Typeface.DEFAULT_BOLD);
        header.setTextColor(Color.parseColor("#374151"));
        header.setPadding(0, dp(4), 0, 0);
        return header;
    }

    private Button makeHostButton(String label, Runnable action) {
        Button button = new Button(this);
        button.setText(label);
        button.setAllCaps(false);
        button.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        button.setOnClickListener(v -> action.run());
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        button.setLayoutParams(lp);
        return button;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private native void nativeResetCounters();

    private native int nativePrimaryDropCount();

    private native int nativeSecondaryDropCount();

    private native int nativePrimaryProbeCount();

    private native long nativeMountPrimary(FrameLayout container);

    private native long nativeMountSecondary(FrameLayout container);

    private native boolean nativeDispatchBack(long handle);

    private native void nativeUnmount(long handle);
}
