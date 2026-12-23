package io.cloudwalkerlabs.kale;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;

import android.app.Activity;
import android.content.Intent;
import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContract;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.app.ActivityOptionsCompat;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.Queue;
import java.util.concurrent.Executor;
import org.junit.Test;

public final class KaleFilePickerTest {
    private static final class ManualExecutor implements Executor {
        private final Queue<Runnable> tasks = new ArrayDeque<>();

        @Override
        public void execute(Runnable command) {
            tasks.add(command);
        }

        int pendingCount() {
            return tasks.size();
        }

        void runNext() {
            Runnable next = tasks.remove();
            next.run();
        }
    }

    private static final class RecordingCompletion implements KaleFilePicker.Completion {
        int runs = 0;
        int releases = 0;

        @Override
        public void run() {
            runs++;
        }

        @Override
        public void release() {
            releases++;
        }
    }

    private static final class FakeDescriptor implements KaleFilePicker.Descriptor {
        final int fd;
        IOException checkErrorException;
        IOException closeException;
        int checkErrorCalls = 0;
        int closeCalls = 0;

        FakeDescriptor(int fd) {
            this.fd = fd;
        }

        @Override
        public int fd() {
            return fd;
        }

        @Override
        public void checkError() throws IOException {
            checkErrorCalls++;
            if (checkErrorException != null) {
                throw checkErrorException;
            }
        }

        @Override
        public void close() throws IOException {
            closeCalls++;
            if (closeException != null) {
                throw closeException;
            }
        }
    }

    private static final class FakeSource implements KaleFilePicker.DocumentSource {
        String name;
        RuntimeException queryException;
        int queryCalls = 0;
        FakeDescriptor descriptor = new FakeDescriptor(42);

        FakeSource(String name) {
            this.name = name;
        }

        @Override
        public String queryDisplayName() {
            queryCalls++;
            if (queryException != null) {
                throw queryException;
            }
            return name;
        }

        @Override
        public KaleFilePicker.Descriptor open() {
            return descriptor;
        }
    }

    @Test
    public void metadataQueryRunsOnWorkerAndDeliversOnMainThread() {
        ManualExecutor main = new ManualExecutor();
        ManualExecutor worker = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        FakeSource source = new FakeSource("report.pdf");

        KaleFilePicker picker = new KaleFilePicker(null, main, worker);
        picker.setCallback(completion);
        picker.resolveDocument(source);

        // Query must not run synchronously on the UI thread.
        assertEquals(0, source.queryCalls);
        assertEquals(1, worker.pendingCount());
        assertEquals(0, main.pendingCount());
        assertEquals(0, completion.runs);
        assertNull(picker.document());

        // Worker resolves metadata and posts delivery back to the main thread.
        worker.runNext();
        assertEquals(1, source.queryCalls);
        assertEquals(0, completion.runs);
        assertEquals(1, main.pendingCount());

        // Main thread delivers the document and releases the callback once.
        main.runNext();
        assertEquals(1, completion.runs);
        assertEquals(1, completion.releases);
        assertNull(picker.error());
        assertNotNull(picker.document());
        assertEquals("report.pdf", picker.document().displayName());
    }

    @Test
    public void abandonDuringInFlightMetadataQueryDropsLateDelivery() {
        ManualExecutor main = new ManualExecutor();
        ManualExecutor worker = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        FakeSource source = new FakeSource("notes.txt");

        KaleFilePicker picker = new KaleFilePicker(null, main, worker);
        picker.setCallback(completion);
        picker.resolveDocument(source);

        // Component is disposed while the worker query is still pending.
        picker.abandon();
        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);

        // Worker finishes and posts to main, which must drop the stale result.
        worker.runNext();
        assertEquals(1, main.pendingCount());
        main.runNext();

        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);
        assertNull(picker.document());
    }

    @Test
    public void abandonBeforeResultSkipsMetadataQuery() {
        ManualExecutor main = new ManualExecutor();
        ManualExecutor worker = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        FakeSource source = new FakeSource("notes.txt");

        KaleFilePicker picker = new KaleFilePicker(null, main, worker);
        picker.setCallback(completion);
        picker.abandon();
        picker.resolveDocument(source);

        assertEquals(0, worker.pendingCount());
        assertEquals(0, main.pendingCount());
        assertEquals(0, source.queryCalls);
        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);
    }

    @Test
    public void abandonLeavesLauncherRegisteredUntilOnResultDrainsIt() {
        ManualExecutor main = new ManualExecutor();
        ManualExecutor worker = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        int[] unregisterCalls = new int[] {0};
        ActivityResultLauncher<Intent> launcher = new ActivityResultLauncher<Intent>() {
            @Override
            public void launch(Intent input, ActivityOptionsCompat options) {}

            @Override
            public void unregister() {
                unregisterCalls[0]++;
            }

            @Override
            public ActivityResultContract<Intent, ?> getContract() {
                return new ActivityResultContracts.StartActivityForResult();
            }
        };

        KaleFilePicker picker = new KaleFilePicker(null, main, worker);
        picker.setCallback(completion);
        picker.setLauncher(launcher);

        picker.abandon();
        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);
        assertEquals(0, main.pendingCount());
        assertEquals(0, unregisterCalls[0]);

        picker.onResult(new ActivityResult(Activity.RESULT_CANCELED, null));
        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);
        assertEquals(0, worker.pendingCount());
        assertEquals(1, main.pendingCount());
        assertEquals(0, unregisterCalls[0]);

        main.runNext();
        assertEquals(1, unregisterCalls[0]);
    }

    @Test
    public void metadataQueryFailureFallsBackToDefaultName() {
        ManualExecutor main = new ManualExecutor();
        ManualExecutor worker = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        FakeSource source = new FakeSource(null);
        source.queryException = new SecurityException("no metadata");

        KaleFilePicker picker = new KaleFilePicker(null, main, worker);
        picker.setCallback(completion);
        picker.resolveDocument(source);

        worker.runNext();
        main.runNext();

        assertEquals(1, completion.runs);
        assertEquals(1, completion.releases);
        assertNotNull(picker.document());
        assertEquals(KaleFilePicker.DEFAULT_DISPLAY_NAME, picker.document().displayName());
    }

    @Test
    public void openDocumentPropagatesPipeErrorsAndClosesCleanly() throws IOException {
        FakeSource source = new FakeSource("stream.bin");
        source.descriptor = new FakeDescriptor(17);
        source.descriptor.checkErrorException = new IOException("Remote error: provider failed");
        source.descriptor.closeException = new IOException("close ignored");

        KaleFilePicker.Document document = new KaleFilePicker.Document(source, "stream.bin");
        KaleFilePicker.OpenDocument open = document.open();

        assertEquals(17, open.fd());
        assertEquals("Remote error: provider failed", open.checkError());
        assertEquals(1, source.descriptor.checkErrorCalls);

        open.close();
        assertEquals(1, source.descriptor.closeCalls);
    }

    @Test
    public void openDocumentCheckErrorReturnsNullOnCleanEof() throws IOException {
        FakeSource source = new FakeSource("clean.txt");
        source.descriptor = new FakeDescriptor(19);

        KaleFilePicker.Document document = new KaleFilePicker.Document(source, "clean.txt");
        KaleFilePicker.OpenDocument open = document.open();

        assertEquals(19, open.fd());
        assertNull(open.checkError());
        assertEquals(1, source.descriptor.checkErrorCalls);

        open.close();
        assertEquals(1, source.descriptor.closeCalls);
    }
}
