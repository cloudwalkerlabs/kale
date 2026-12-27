package io.cloudwalkerlabs.kale;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertSame;

import android.app.Activity;
import android.content.Intent;
import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContract;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.app.ActivityOptionsCompat;
import java.util.ArrayDeque;
import java.util.Queue;
import java.util.concurrent.Executor;
import org.junit.Test;

public final class KaleActivityResultTest {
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
            tasks.remove().run();
        }
    }

    private static final class RecordingCompletion implements KaleActivityResult.Completion {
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

    private static final class RecordingLauncher extends ActivityResultLauncher<Intent> {
        int unregisters = 0;

        @Override
        public void launch(Intent input, ActivityOptionsCompat options) {}

        @Override
        public void unregister() {
            unregisters++;
        }

        @Override
        public ActivityResultContract<Intent, ?> getContract() {
            return new ActivityResultContracts.StartActivityForResult();
        }
    }

    @Test
    public void okResultDeliversCodeAndDataAndDefersUnregister() {
        ManualExecutor main = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        RecordingLauncher launcher = new RecordingLauncher();
        Intent data = new Intent();

        KaleActivityResult request = new KaleActivityResult(main);
        request.setCallback(completion);
        request.setLauncher(launcher);
        request.onResult(new ActivityResult(Activity.RESULT_OK, data));

        assertEquals(Activity.RESULT_OK, request.resultCode());
        assertSame(data, request.data());
        assertNull(request.error());
        assertEquals(1, completion.runs);
        assertEquals(1, completion.releases);
        assertEquals(0, launcher.unregisters);
        assertEquals(1, main.pendingCount());

        main.runNext();
        assertEquals(1, launcher.unregisters);
    }

    @Test
    public void canceledResultReportsCanceledWithoutError() {
        ManualExecutor main = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        RecordingLauncher launcher = new RecordingLauncher();

        KaleActivityResult request = new KaleActivityResult(main);
        request.setCallback(completion);
        request.setLauncher(launcher);
        request.onResult(new ActivityResult(Activity.RESULT_CANCELED, null));

        assertEquals(Activity.RESULT_CANCELED, request.resultCode());
        assertNull(request.data());
        assertNull(request.error());
        assertEquals(1, completion.runs);
        assertEquals(1, completion.releases);
    }

    @Test
    public void abandonReleasesCallbackAndDrainsLateResultWithoutInvoking() {
        ManualExecutor main = new ManualExecutor();
        RecordingCompletion completion = new RecordingCompletion();
        RecordingLauncher launcher = new RecordingLauncher();

        KaleActivityResult request = new KaleActivityResult(main);
        request.setCallback(completion);
        request.setLauncher(launcher);
        request.abandon();

        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);
        assertEquals(0, launcher.unregisters);

        request.onResult(new ActivityResult(Activity.RESULT_OK, new Intent()));
        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);
        assertEquals(1, main.pendingCount());

        main.runNext();
        assertEquals(1, launcher.unregisters);
    }
}
