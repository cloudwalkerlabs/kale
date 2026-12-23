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
import java.util.concurrent.Executor;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Single-use bridge between the host activity's result registry and Rust. */
final class KaleFilePicker {
    static final String DEFAULT_DISPLAY_NAME = "Selected document";

    private static final ExecutorService METADATA_EXECUTOR =
            Executors.newCachedThreadPool(runnable -> {
                Thread thread = new Thread(runnable, "kale-file-picker-metadata");
                thread.setDaemon(true);
                return thread;
            });

    interface Completion {
        void run();

        void release();
    }

    interface Descriptor {
        int fd();

        void checkError() throws IOException;

        void close() throws IOException;
    }

    interface DocumentSource {
        String queryDisplayName();

        Descriptor open() throws IOException;
    }

    private ActivityResultLauncher<Intent> launcher;
    private Completion callback;
    private Document document;
    private String error;
    private final ContentResolver resolver;
    private final Executor mainExecutor;
    private final Executor metadataExecutor;

    KaleFilePicker(Activity activity) {
        this(
                activity.getApplicationContext().getContentResolver(),
                new Handler(Looper.getMainLooper())::post,
                METADATA_EXECUTOR);
    }

    KaleFilePicker(ContentResolver resolver, Executor mainExecutor, Executor metadataExecutor) {
        this.resolver = resolver;
        this.mainExecutor = mainExecutor;
        this.metadataExecutor = metadataExecutor;
    }

    String launch(Activity activity, NativeCallback completion) {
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

    void setCallback(Completion completion) {
        callback = completion;
    }

    void setLauncher(ActivityResultLauncher<Intent> launcher) {
        this.launcher = launcher;
    }

    void onResult(ActivityResult result) {
        // Let the registry finish dispatching before unregistering this key.
        mainExecutor.execute(this::unregister);
        if (callback == null) {
            return;
        }
        if (result.getResultCode() == Activity.RESULT_OK) {
            Intent data = result.getData();
            Uri uri = data == null ? null : data.getData();
            if (uri == null) {
                finishWithError("The Android document picker returned no URI");
            } else {
                resolveDocument(new ContentResolverSource(resolver, uri));
            }
        } else if (result.getResultCode() == Activity.RESULT_CANCELED) {
            finishNow();
        } else {
            finishWithError("Unexpected Android document picker result");
        }
    }

    void resolveDocument(DocumentSource source) {
        if (callback == null) {
            return;
        }
        try {
            metadataExecutor.execute(() -> {
                String name = DEFAULT_DISPLAY_NAME;
                try {
                    String resolvedName = source.queryDisplayName();
                    if (resolvedName != null && !resolvedName.isEmpty()) {
                        name = resolvedName;
                    }
                } catch (RuntimeException ignored) {
                    // Some document providers expose a stream without metadata.
                } finally {
                    Document resolved = new Document(source, name);
                    mainExecutor.execute(() -> finishWithDocument(resolved));
                }
            });
        } catch (RuntimeException ignored) {
            finishWithDocument(new Document(source, DEFAULT_DISPLAY_NAME));
        }
    }

    private void finishWithDocument(Document resolved) {
        if (callback == null) {
            return;
        }
        document = resolved;
        finishNow();
    }

    private void finishWithError(String message) {
        if (callback == null) {
            return;
        }
        error = message;
        finishNow();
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

    void abandon() {
        // Leave the launcher registered so onResult() drains any in-flight
        // ActivityResult instead of letting ActivityResultRegistry persist it
        // under this one-use UUID key.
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

    private static String formatException(Throwable exception) {
        String message = exception.getMessage();
        return (message == null || message.isEmpty())
                ? exception.getClass().getSimpleName()
                : message;
    }

    private static final class ContentResolverSource implements DocumentSource {
        private final ContentResolver resolver;
        private final Uri uri;

        ContentResolverSource(ContentResolver resolver, Uri uri) {
            this.resolver = resolver;
            this.uri = uri;
        }

        @Override
        public String queryDisplayName() {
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
            return DEFAULT_DISPLAY_NAME;
        }

        @Override
        public Descriptor open() throws IOException {
            ParcelFileDescriptor file = resolver.openFileDescriptor(uri, "r");
            if (file == null) {
                throw new IOException("The document provider returned no descriptor");
            }
            try {
                return new ParcelDescriptor(file);
            } catch (RuntimeException exception) {
                try {
                    file.close();
                } catch (IOException | RuntimeException suppressed) {
                    exception.addSuppressed(suppressed);
                }
                throw exception;
            }
        }
    }

    private static final class ParcelDescriptor implements Descriptor {
        private final ParcelFileDescriptor file;
        private final int fd;

        ParcelDescriptor(ParcelFileDescriptor file) {
            this.file = file;
            this.fd = file.getFd();
        }

        @Override
        public int fd() {
            return fd;
        }

        @Override
        public void checkError() throws IOException {
            file.checkError();
        }

        @Override
        public void close() throws IOException {
            file.close();
        }
    }

    static final class Document {
        private final DocumentSource source;
        private final String displayName;

        Document(DocumentSource source, String displayName) {
            this.source = source;
            this.displayName = displayName;
        }

        String displayName() {
            return displayName;
        }

        OpenDocument open() throws IOException {
            return new OpenDocument(source.open());
        }
    }

    static final class OpenDocument {
        private final Descriptor descriptor;

        OpenDocument(Descriptor descriptor) {
            this.descriptor = descriptor;
        }

        int fd() {
            return descriptor.fd();
        }

        String checkError() {
            try {
                descriptor.checkError();
                return null;
            } catch (IOException | RuntimeException exception) {
                return formatException(exception);
            }
        }

        void close() {
            try {
                descriptor.close();
            } catch (IOException | RuntimeException ignored) {
                // Rust Drop cannot propagate close errors.
            }
        }
    }
}
