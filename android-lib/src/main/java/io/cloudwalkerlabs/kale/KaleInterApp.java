package io.cloudwalkerlabs.kale;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import java.lang.ref.WeakReference;

/**
 * Inter-app helpers for {@link KaleActivity}: opening external URLs, presenting
 * the Android share chooser, consuming inbound {@code ACTION_VIEW} deep-link
 * intents, and returning results when launched for a result.
 */
final class KaleInterApp {
    private static final String NOTIFICATION_ACTION = "io.cloudwalkerlabs.kale.OPEN_NOTIFICATION";
    private static WeakReference<KaleActivity> activeHost = new WeakReference<>(null);

    private KaleInterApp() {}

    static void attach(KaleActivity activity) {
        activeHost = new WeakReference<>(activity);
    }

    static void detach(KaleActivity activity) {
        if (activeHost.get() == activity) {
            activeHost.clear();
        }
    }

    static Activity activeActivity() {
        return activeHost.get();
    }

    static void consume(Intent intent) {
        if (intent == null) {
            return;
        }
        String action = intent.getAction();
        if (action == null || NOTIFICATION_ACTION.equals(action)) {
            return;
        }
        if ((intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
            return;
        }
        if (!Intent.ACTION_VIEW.equals(action)) {
            return;
        }
        String url = intent.getDataString();
        if (url == null || url.isEmpty()) {
            return;
        }
        // Consume once so returning to this activity never replays the URL.
        intent.setAction(null);
        intent.setData(null);
        nativeOpenUrl(url);
    }

    /**
     * Opens an external URL via {@link Intent#ACTION_VIEW}.
     * Returns 1 when launched, 0 when no handler exists, or -1 on error / no active host.
     */
    static int openUrl(String url) {
        Activity activity = activeHost.get();
        if (activity == null || url == null || url.isEmpty()) {
            return -1;
        }
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            activity.startActivity(intent);
            return 1;
        } catch (ActivityNotFoundException notFound) {
            return 0;
        } catch (RuntimeException error) {
            return -1;
        }
    }

    /**
     * Presents the system share sheet via {@link Intent#ACTION_SEND}.
     * Returns {@code null} on success or an error string on failure.
     */
    static String share(String title, String text) {
        Activity activity = activeHost.get();
        if (activity == null) {
            return "The host activity is unavailable";
        }
        if (text == null || text.isEmpty()) {
            return "Share content is empty";
        }
        try {
            Intent send = new Intent(Intent.ACTION_SEND)
                    .setType("text/plain")
                    .putExtra(Intent.EXTRA_TEXT, text);
            if (title != null && !title.isEmpty()) {
                send.putExtra(Intent.EXTRA_SUBJECT, title);
            }
            Intent chooser = Intent.createChooser(send, title);
            activity.startActivity(chooser);
            return null;
        } catch (RuntimeException error) {
            String message = error.getMessage();
            return (message == null || message.isEmpty())
                    ? error.getClass().getSimpleName()
                    : message;
        }
    }

    static void finishWithResult(Activity activity, int resultCode, Intent data) {
        if (activity == null) {
            return;
        }
        activity.setResult(resultCode, data);
        activity.finish();
    }

    private static native void nativeOpenUrl(String url);
}
