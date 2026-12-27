package io.cloudwalkerlabs.kale;

import android.app.Activity;
import android.content.Intent;
import android.os.Handler;
import android.os.Looper;
import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.ActivityResultRegistryOwner;
import androidx.activity.result.contract.ActivityResultContracts;
import java.util.UUID;
import java.util.concurrent.Executor;

/**
 * Single-use bridge between a host activity's {@link androidx.activity.result.ActivityResultRegistry}
 * and Rust for launching arbitrary Android {@link Intent}s for a result.
 */
final class KaleActivityResult {
    interface Completion {
        void run();

        void release();
    }

    private final Executor mainExecutor;
    private ActivityResultLauncher<Intent> launcher;
    private Completion callback;
    private int resultCode = Activity.RESULT_CANCELED;
    private Intent data;
    private String error;

    KaleActivityResult() {
        this(new Handler(Looper.getMainLooper())::post);
    }

    KaleActivityResult(Executor mainExecutor) {
        this.mainExecutor = mainExecutor;
    }

    String launch(Activity activity, Intent intent, NativeCallback completion) {
        setCallback(new Completion() {
            @Override
            public void run() {
                completion.run();
            }

            @Override
            public void release() {
                completion.release();
            }
        });
        if (!(activity instanceof ActivityResultRegistryOwner)) {
            abandon();
            return "The host activity must provide an ActivityResultRegistry";
        }
        if (intent == null) {
            abandon();
            return "Intent must not be null";
        }

        ActivityResultRegistryOwner host = (ActivityResultRegistryOwner) activity;
        try {
            launcher = host.getActivityResultRegistry().register(
                    "kale:result:" + UUID.randomUUID(),
                    new ActivityResultContracts.StartActivityForResult(),
                    this::onResult);
            launcher.launch(intent);
            return null;
        } catch (RuntimeException exception) {
            unregister();
            abandon();
            String message = exception.getMessage();
            if (message == null || message.isEmpty()) {
                return exception.getClass().getSimpleName();
            }
            return exception.getClass().getSimpleName() + ": " + message;
        }
    }

    void setCallback(Completion completion) {
        this.callback = completion;
    }

    void setLauncher(ActivityResultLauncher<Intent> launcher) {
        this.launcher = launcher;
    }

    void onResult(ActivityResult result) {
        // Let ActivityResultRegistry finish dispatching before unregistering this key.
        mainExecutor.execute(this::unregister);
        if (callback == null) {
            return;
        }
        if (result == null) {
            error = "The activity returned no result";
        } else {
            resultCode = result.getResultCode();
            data = result.getData();
        }
        finishNow();
    }

    void abandon() {
        // Leave the launcher registered so onResult() drains any in-flight
        // ActivityResult instead of letting ActivityResultRegistry persist it
        // under this one-use UUID key.
        if (callback != null) {
            callback.release();
            callback = null;
        }
    }

    int resultCode() {
        return resultCode;
    }

    Intent data() {
        return data;
    }

    String error() {
        return error;
    }

    private void finishNow() {
        Completion completion = callback;
        callback = null;
        if (completion == null) {
            return;
        }
        try {
            completion.run();
        } finally {
            completion.release();
        }
    }

    private void unregister() {
        if (launcher != null) {
            launcher.unregister();
            launcher = null;
        }
    }
}
