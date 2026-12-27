package io.cloudwalkerlabs.kale;

import android.app.Activity;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import androidx.activity.ComponentActivity;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.content.ContextCompat;
import androidx.lifecycle.DefaultLifecycleObserver;
import androidx.lifecycle.LifecycleOwner;
import androidx.savedstate.SavedStateRegistry;
import java.util.Arrays;

/** One permission launcher per activity. Install in onCreate after super.onCreate. */
public final class KalePermissions implements DefaultLifecycleObserver {
    /** Embedded hosts can supply the same launcher to all their mounted views. */
    public interface Host {
        KalePermissions kalePermissions();
    }

    interface Completion {
        void run();

        void release();
    }

    private static final String KEY = "io.cloudwalkerlabs.kale.permissions";
    private final ActivityResultLauncher<String> launcher;
    private boolean pending;
    private Completion callback;

    public KalePermissions(ComponentActivity activity) {
        SavedStateRegistry state = activity.getSavedStateRegistry();
        Bundle saved = state.consumeRestoredStateForKey(KEY);
        pending = saved != null && saved.getBoolean("pending");
        state.registerSavedStateProvider(KEY, () -> {
            Bundle bundle = new Bundle();
            bundle.putBoolean("pending", pending);
            return bundle;
        });
        launcher = activity.getActivityResultRegistry().register(
                KEY, activity, new ActivityResultContracts.RequestPermission(),
                ignored -> finish());
        activity.getLifecycle().addObserver(this);
    }

    KalePermissions(ActivityResultLauncher<String> launcher, boolean restoredPending) {
        this.launcher = launcher;
        this.pending = restoredPending;
    }

    // Keep the result codes in sync with android/permissions.rs.
    static int check(Activity activity, String permission) throws PackageManager.NameNotFoundException {
        if (activity.isDestroyed() || activity.isFinishing()) return -1;
        String[] declared = packagePermissions(activity);
        if (declared == null || !Arrays.asList(declared).contains(permission)) return -2;
        return ContextCompat.checkSelfPermission(activity, permission)
                == PackageManager.PERMISSION_GRANTED ? 1 : 0;
    }

    @SuppressWarnings("deprecation")
    private static String[] packagePermissions(Activity activity)
            throws PackageManager.NameNotFoundException {
        PackageManager manager = activity.getPackageManager();
        String pkg = activity.getPackageName();
        PackageInfo info = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
                ? manager.getPackageInfo(
                        pkg, PackageManager.PackageInfoFlags.of(PackageManager.GET_PERMISSIONS))
                : manager.getPackageInfo(pkg, PackageManager.GET_PERMISSIONS);
        return info.requestedPermissions;
    }

    static int launch(Activity activity, String permission, NativeCallback callback) {
        if (!(activity instanceof Host)) return -1;
        KalePermissions host = ((Host) activity).kalePermissions();
        if (host == null || activity.isDestroyed() || activity.isFinishing()) return -1;
        return host.launchPermission(permission, wrap(callback));
    }

    int launchPermission(String permission, Completion completion) {
        if (pending) return -3;

        pending = true;
        callback = completion;
        try {
            launcher.launch(permission);
            return 0;
        } catch (RuntimeException failure) {
            pending = false;
            callback = null;
            throw failure;
        }
    }

    void finish() {
        // After recreation the restored result drains the slot without
        // calling into the previous component or starting a new action.
        pending = false;
        Completion completion = callback;
        callback = null;
        if (completion != null) {
            try {
                completion.run();
            } finally {
                completion.release();
            }
        }
    }

    boolean isPending() {
        return pending;
    }

    @Override
    public void onDestroy(LifecycleOwner owner) {
        Completion completion = callback;
        callback = null;
        if (completion != null) {
            completion.release();
        }
    }

    private static Completion wrap(NativeCallback callback) {
        return new Completion() {
            @Override
            public void run() {
                callback.run();
            }

            @Override
            public void release() {
                callback.release();
            }
        };
    }
}
