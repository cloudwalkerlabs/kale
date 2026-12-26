package io.cloudwalkerlabs.kale;

import android.Manifest;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.app.NotificationCompat;
import java.lang.ref.WeakReference;

/** Process-wide posting uses the application context. Only a prompt needs a live activity. */
final class KaleNotifications {
    private static final String CHANNEL = "kale.local";
    private static final String ACTION = "io.cloudwalkerlabs.kale.OPEN_NOTIFICATION";
    private static final String PREFS = "kale.notifications";
    private static Context context;
    private static WeakReference<KaleNotifications> host = new WeakReference<>(null);
    private final ActivityResultLauncher<String> launcher;

    KaleNotifications(KaleActivity activity) {
        context = activity.getApplicationContext();
        host = new WeakReference<>(this);
        launcher = activity.registerForActivityResult(new ActivityResultContracts.RequestPermission(),
                granted -> nativePermissionResult());
    }

    void destroy(boolean changingConfigurations) {
        if (host.get() == this) {
            host.clear();
            if (!changingConfigurations) {
                nativePermissionResult();
            }
        }
    }

    static void consume(Intent intent) {
        if (intent == null || !ACTION.equals(intent.getAction())) return;
        boolean fromHistory = (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        Uri data = intent.getData();
        // Consume once, including when Android recreates the activity.
        intent.setAction(null);
        intent.setData(null);
        if (fromHistory) return;
        if (data != null && "kale".equals(data.getScheme()) && "notification".equals(data.getHost())) {
            String id = data.getLastPathSegment();
            if (id != null) nativeOpen(id);
        }
    }

    private static NotificationManager manager() {
        return context.getSystemService(NotificationManager.class);
    }

    // Keep in sync with the Rust adapter. No channel is created just to query settings.
    static int permission() {
        if (context == null) return -1;
        NotificationManager manager = manager();
        if (manager == null) return -1;
        if (Build.VERSION.SDK_INT >= 33 &&
                context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            return context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("asked", false) ? 2 : 0;
        }
        NotificationChannel channel = manager.getNotificationChannel(CHANNEL);
        return manager.areNotificationsEnabled() &&
                (channel == null || channel.getImportance() != NotificationManager.IMPORTANCE_NONE) ? 1 : 2;
    }

    static boolean request() {
        KaleNotifications active = host.get();
        if (active == null || Build.VERSION.SDK_INT < 33) return false;
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("asked", true).apply();
        active.launcher.launch(Manifest.permission.POST_NOTIFICATIONS);
        return true;
    }

    static void post(String id, String title, String body) {
        NotificationManager manager = manager();
        if (manager.getNotificationChannel(CHANNEL) == null) {
            manager.createNotificationChannel(new NotificationChannel(CHANNEL,
                    context.getApplicationInfo().loadLabel(context.getPackageManager()),
                    NotificationManager.IMPORTANCE_DEFAULT));
        }
        // PendingIntent identity excludes extras. The URI distinguishes different
        // notifications even if the system is still holding an older intent.
        Intent intent = new Intent(context, KaleActivity.class)
                .setAction(ACTION)
                .setData(Uri.parse("kale://notification/" + id))
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        PendingIntent open = PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE);
        int icon = context.getResources().getIdentifier("kale_notification", "drawable", context.getPackageName());
        if (icon == 0) icon = android.R.drawable.stat_notify_more;
        manager.notify(id, 0, new NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(icon)
                .setContentTitle(title)
                .setContentText(body)
                .setContentIntent(open)
                .setAutoCancel(true)
                .build());
    }

    static void withdraw(String id) {
        manager().cancel(id, 0);
    }

    private static native void nativeOpen(String id);
    private static native void nativePermissionResult();
}
