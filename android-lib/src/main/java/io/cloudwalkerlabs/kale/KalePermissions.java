package io.cloudwalkerlabs.kale;

import android.app.Activity;
import android.content.pm.PackageManager;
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

    private static final String KEY = "io.cloudwalkerlabs.kale.permissions";
    private final ActivityResultLauncher<String> launcher;
    private boolean pending;
    private NativeCallback callback;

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

    // Keep the result codes in sync with android/permissions.rs.
    static int check(Activity activity, String permission) throws PackageManager.NameNotFoundException {
        if (activity.isDestroyed() || activity.isFinishing()) return -1;
        String[] declared = activity.getPackageManager()
                .getPackageInfo(activity.getPackageName(), PackageManager.GET_PERMISSIONS)
                .requestedPermissions;
        if (declared == null || !Arrays.asList(declared).contains(permission)) return -2;
        return ContextCompat.checkSelfPermission(activity, permission)
                == PackageManager.PERMISSION_GRANTED ? 1 : 0;
    }

    static int launch(Activity activity, String permission, NativeCallback callback) {
        if (!(activity instanceof Host)) return -1;
        KalePermissions host = ((Host) activity).kalePermissions();
        if (host == null || activity.isDestroyed() || activity.isFinishing()) return -1;
        if (host.pending) return -3;

        host.pending = true;
        host.callback = callback;
        try {
            host.launcher.launch(permission);
            return 0;
        } catch (RuntimeException failure) {
            host.pending = false;
            host.callback = null;
            throw failure;
        }
    }

    private void finish() {
        // After recreation the restored result drains the slot without
        // calling into the previous component or starting a new action.
        pending = false;
        NativeCallback completion = callback;
        callback = null;
        if (completion != null) {
            try {
                completion.run();
            } finally {
                completion.release();
            }
        }
    }

    @Override
    public void onDestroy(LifecycleOwner owner) {
        if (callback != null) {
            callback.release();
            callback = null;
        }
    }
}
