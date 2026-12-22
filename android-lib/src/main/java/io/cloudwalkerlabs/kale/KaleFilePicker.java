package io.cloudwalkerlabs.kale;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.ActivityResultRegistryOwner;
import androidx.activity.result.contract.ActivityResultContracts;

import java.io.IOException;
import java.util.UUID;

/** Single-use bridge between the host activity's result registry and Rust. */
final class KaleFilePicker {
    private ActivityResultLauncher<Intent> launcher;
    private NativeCallback callback;
    private Document document;
    private String error;
    private final ContentResolver resolver;

    KaleFilePicker(Activity activity) {
        resolver = activity.getApplicationContext().getContentResolver();
    }

    String launch(Activity activity, NativeCallback completion) {
        callback = completion;
        if (!(activity instanceof ActivityResultRegistryOwner)) {
            abandon();
            return "The host activity must provide an ActivityResultRegistry";
        }

        ActivityResultRegistryOwner host = (ActivityResultRegistryOwner) activity;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*");
        try {
            launcher = host.getActivityResultRegistry().register(
                    "kale:file:" + UUID.randomUUID(),
                    new ActivityResultContracts.StartActivityForResult(),
                    this::onResult);
            launcher.launch(intent);
            return null;
        } catch (RuntimeException exception) {
            unregister();
            abandon();
            return "Could not launch the Android document picker: " + exception.getClass().getSimpleName();
        }
    }

    private void onResult(ActivityResult result) {
        NativeCallback completion = callback;
        callback = null;
        // Let the registry finish dispatching before unregistering this key.
        new Handler(Looper.getMainLooper()).post(this::unregister);
        if (completion == null) {
            return;
        }
        try {
            if (result.getResultCode() == Activity.RESULT_OK) {
                Intent data = result.getData();
                Uri uri = data == null ? null : data.getData();
                if (uri == null) {
                    error = "The Android document picker returned no URI";
                } else {
                    document = new Document(resolver, uri);
                }
            } else if (result.getResultCode() != Activity.RESULT_CANCELED) {
                error = "Unexpected Android document picker result";
            }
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

    void abandon() {
        if (callback != null) {
            callback.release();
            callback = null;
        }
    }

    Document document() {
        return document;
    }

    String error() {
        return error;
    }

    static final class Document {
        private final ContentResolver resolver;
        private final Uri uri;

        Document(ContentResolver resolver, Uri uri) {
            this.resolver = resolver;
            this.uri = uri;
        }

        String displayName() {
            try (Cursor cursor = resolver.query(
                    uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                if (cursor != null && cursor.moveToFirst()) {
                    int index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                    if (index >= 0) {
                        String name = cursor.getString(index);
                        if (name != null && !name.isEmpty()) {
                            return name;
                        }
                    }
                }
            } catch (RuntimeException ignored) {
                // Some document providers expose a stream without metadata.
            }
            return "Selected document";
        }

        int openFd() throws IOException {
            try (ParcelFileDescriptor file = resolver.openFileDescriptor(uri, "r")) {
                if (file == null) {
                    throw new IOException("The document provider returned no descriptor");
                }
                return file.detachFd();
            }
        }
    }
}
