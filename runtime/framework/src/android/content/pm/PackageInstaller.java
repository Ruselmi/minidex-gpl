package android.content.pm;

import android.content.Intent;
import android.content.IntentSender;

public class PackageInstaller {
    public static final String ACTION_INSTALL_PACKAGE = "android.intent.action.INSTALL_PACKAGE";
    public static final String ACTION_UNINSTALL_PACKAGE = "android.intent.action.UNINSTALL_PACKAGE";
    public static final int STATUS_PENDING_USER_ACTION = -1;
    public static final int STATUS_SUCCESS = 0;
    public static final int STATUS_FAILURE = 1;
    public static final int STATUS_FAILURE_BLOCKED = 2;
    public static final int STATUS_FAILURE_ABORTED = 3;
    public static final int STATUS_FAILURE_INVALID = 4;
    public static final int STATUS_FAILURE_CONFLICT = 5;
    public static final int STATUS_FAILURE_STORAGE = 6;
    public static final int STATUS_FAILURE_INCOMPATIBLE = 7;

    public static class SessionParams {
        public static final int MODE_INVALID = -1;
        public static final int MODE_FULL_INSTALL = 1;
        public static final int MODE_INHERIT_EXISTING = 2;

        public int mode = MODE_FULL_INSTALL;

        public SessionParams(int mode) {
            this.mode = mode;
        }
    }

    public static class Session {
        private final int sessionId;

        Session(int sessionId) {
            this.sessionId = sessionId;
        }

        public int getSessionId() {
            return sessionId;
        }

        public void commit(IntentSender statusReceiver) {}

        public void abandon() {}

        public void close() {}
    }

    public PackageInstaller() {}

    public Session openSession(SessionParams params) {
        return new Session(1);
    }

    public void uninstall(String packageName, IntentSender statusReceiver) {}

    public int[] getMySessions() {
        return new int[0];
    }

    public java.util.List getAllSessions() { return null; }
    public static class SessionInfo {
        public java.lang.String getAppPackageName() { return null; }
    }
}
