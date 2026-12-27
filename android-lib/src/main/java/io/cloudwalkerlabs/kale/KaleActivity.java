package io.cloudwalkerlabs.kale;

import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import androidx.activity.ComponentActivity;
import androidx.activity.OnBackPressedCallback;

/**
 * Hosts a Rust component tree. The native library is named by the activity's
 * {@code io.cloudwalkerlabs.kale.lib_name} meta-data, like {@code android.app.NativeActivity}:
 *
 * <pre>{@code
 * <activity android:name="io.cloudwalkerlabs.kale.KaleActivity" android:exported="true">
 *     <meta-data android:name="io.cloudwalkerlabs.kale.lib_name" android:value="my_app" />
 * </activity>
 * }</pre>
 *
 * The library declares its entry point with {@code ui_core::android_main!}.
 */
public class KaleActivity extends ComponentActivity implements KalePermissions.Host {
    public static final String META_LIB_NAME = "io.cloudwalkerlabs.kale.lib_name";
    private static final int ACTIVE = 0;
    private static final int INACTIVE = 1;
    private static final int BACKGROUND = 2;

    private long nativeHandle;
    private KaleNotifications notifications;
    private KalePermissions permissions;

    @Override
    public KalePermissions kalePermissions() {
        return permissions;
    }
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            long handle = nativeHandle;
            if (handle != 0 && nativeOnBack(handle)) {
                return;
            }
            setEnabled(false);
            try {
                getOnBackPressedDispatcher().onBackPressed();
            } finally {
                setEnabled(nativeHandle != 0 && handle == nativeHandle);
            }
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        System.loadLibrary(libraryName());
        notifications = new KaleNotifications(this);
        permissions = new KalePermissions(this);
        KaleNotifications.consume(getIntent());
        nativeHandle = nativeCreate();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        KaleNotifications.consume(intent);
    }

    @Override
    protected void onStart() {
        super.onStart();
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, INACTIVE);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, ACTIVE);
        }
    }

    @Override
    protected void onPause() {
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, INACTIVE);
        }
        super.onPause();
    }

    @Override
    protected void onStop() {
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, BACKGROUND);
        }
        super.onStop();
    }

    private void enableKaleBackHandler() {
        backCallback.setEnabled(true);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        KaleWindowLayout windowLayout = findWindowLayout();
        boolean observed = windowLayout != null && windowLayout.observeKeyEvent(event);
        try {
            return super.dispatchKeyEvent(event);
        } finally {
            if (observed) {
                windowLayout.finishKeyEvent(event);
            }
        }
    }

    private KaleWindowLayout findWindowLayout() {
        ViewGroup content = findViewById(android.R.id.content);
        if (content != null && content.getChildCount() > 0) {
            View child = content.getChildAt(0);
            if (child instanceof KaleWindowLayout) {
                return (KaleWindowLayout) child;
            }
        }
        return null;
    }

    @Override
    public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        if (nativeHandle != 0) {
            nativeThemeChanged(nativeHandle, configuration.uiMode);
        }
    }

    @Override
    protected void onDestroy() {
        long handle = nativeHandle;
        nativeHandle = 0;
        if (handle != 0) {
            nativeDestroy(handle);
        }
        if (notifications != null) {
            notifications.destroy(isChangingConfigurations());
            notifications = null;
        }
        super.onDestroy();
    }

    private String libraryName() {
        try {
            ActivityInfo info = getPackageManager()
                    .getActivityInfo(getComponentName(), PackageManager.GET_META_DATA);
            String name = info.metaData != null ? info.metaData.getString(META_LIB_NAME) : null;
            if (name == null) {
                throw new IllegalStateException("Missing <meta-data android:name=\"" + META_LIB_NAME + "\">");
            }
            return name;
        } catch (PackageManager.NameNotFoundException e) {
            throw new IllegalStateException(e);
        }
    }

    private native long nativeCreate();

    private native void nativeDestroy(long handle);

    private native void nativeLifecycle(long handle, int state);

    private native boolean nativeOnBack(long handle);

    private native void nativeThemeChanged(long handle, int uiMode);
}
