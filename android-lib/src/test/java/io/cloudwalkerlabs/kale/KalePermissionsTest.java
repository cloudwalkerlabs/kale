package io.cloudwalkerlabs.kale;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContract;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.app.ActivityOptionsCompat;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

public final class KalePermissionsTest {
    private static final class RecordingLauncher extends ActivityResultLauncher<String> {
        final List<String> launched = new ArrayList<>();
        RuntimeException failure;

        @Override
        public void launch(String input, ActivityOptionsCompat options) {
            launched.add(input);
            if (failure != null) {
                throw failure;
            }
        }

        @Override
        public void unregister() {}

        @Override
        public ActivityResultContract<String, ?> getContract() {
            return new ActivityResultContracts.RequestPermission();
        }
    }

    private static final class RecordingCompletion implements KalePermissions.Completion {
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

    @Test
    public void launchIsExclusiveAndFinishRunsAndReleasesCallbackOnce() {
        RecordingLauncher launcher = new RecordingLauncher();
        KalePermissions permissions = new KalePermissions(launcher, false);
        RecordingCompletion first = new RecordingCompletion();
        RecordingCompletion second = new RecordingCompletion();

        assertEquals(0, permissions.launchPermission("android.permission.CAMERA", first));
        assertTrue(permissions.isPending());
        assertEquals(List.of("android.permission.CAMERA"), launcher.launched);

        // A second launch while pending returns Busy (-3) without invoking the launcher.
        assertEquals(-3, permissions.launchPermission("android.permission.RECORD_AUDIO", second));
        assertEquals(1, launcher.launched.size());
        assertEquals(0, second.runs);
        assertEquals(0, second.releases);

        permissions.finish();
        assertFalse(permissions.isPending());
        assertEquals(1, first.runs);
        assertEquals(1, first.releases);

        // A duplicate finish is a no-op.
        permissions.finish();
        assertEquals(1, first.runs);
        assertEquals(1, first.releases);
    }

    @Test
    public void restoredPendingBlocksNewLaunchUntilDrained() {
        RecordingLauncher launcher = new RecordingLauncher();
        KalePermissions permissions = new KalePermissions(launcher, true);
        RecordingCompletion blocked = new RecordingCompletion();
        RecordingCompletion afterDrain = new RecordingCompletion();

        assertTrue(permissions.isPending());
        assertEquals(-3, permissions.launchPermission("android.permission.CAMERA", blocked));
        assertTrue(launcher.launched.isEmpty());

        // Restored result drains pending without calling any component callback.
        permissions.finish();
        assertFalse(permissions.isPending());
        assertEquals(0, blocked.runs);
        assertEquals(0, blocked.releases);

        // Subsequent launches proceed normally.
        assertEquals(0, permissions.launchPermission("android.permission.CAMERA", afterDrain));
        assertEquals(List.of("android.permission.CAMERA"), launcher.launched);
        permissions.finish();
        assertEquals(1, afterDrain.runs);
        assertEquals(1, afterDrain.releases);
    }

    @Test
    public void launcherExceptionResetsPendingSoRetryCanLaunch() {
        RecordingLauncher launcher = new RecordingLauncher();
        launcher.failure = new IllegalStateException("launcher failed");
        KalePermissions permissions = new KalePermissions(launcher, false);
        RecordingCompletion first = new RecordingCompletion();
        RecordingCompletion retry = new RecordingCompletion();

        try {
            permissions.launchPermission("android.permission.CAMERA", first);
            fail("expected RuntimeException");
        } catch (IllegalStateException expected) {
            assertEquals("launcher failed", expected.getMessage());
        }
        assertFalse(permissions.isPending());
        assertEquals(0, first.runs);
        assertEquals(0, first.releases);

        launcher.failure = null;
        assertEquals(0, permissions.launchPermission("android.permission.CAMERA", retry));
        permissions.finish();
        assertEquals(1, retry.runs);
        assertEquals(1, retry.releases);
    }

    @Test
    public void onDestroyReleasesInFlightCallbackWithoutRunningIt() {
        RecordingLauncher launcher = new RecordingLauncher();
        KalePermissions permissions = new KalePermissions(launcher, false);
        RecordingCompletion completion = new RecordingCompletion();

        assertEquals(0, permissions.launchPermission("android.permission.RECORD_AUDIO", completion));
        permissions.onDestroy(null);

        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);

        // Late finish after destroy must not re-run or double-release.
        permissions.finish();
        assertEquals(0, completion.runs);
        assertEquals(1, completion.releases);
    }
}
