package android.app;

import android.content.Context;
import android.content.Intent;

public abstract class Service extends Context {
    public static final int START_CONTINUATION_MASK = 0xf;
    public static final int START_STICKY_COMPATIBILITY = 0;
    public static final int START_STICKY = 1;
    public static final int START_NOT_STICKY = 2;
    public static final int START_REDELIVER_INTENT = 3;

    private boolean stopped;

    public Service() {}

    public void onCreate() {}

    public int onStartCommand(Intent intent, int flags, int startId) {
        return START_STICKY;
    }

    public void onDestroy() {}

    public void onTaskRemoved(Intent rootIntent) {}

    public Object onBind(Intent intent) {
        return null;
    }

    public boolean onUnbind(Intent intent) {
        return false;
    }

    public void onRebind(Intent intent) {}

    public void stopSelf() {
        stopped = true;
    }

    public void stopSelf(int startId) {
        stopped = true;
    }

    public boolean stopSelfResult(int startId) {
        stopped = true;
        return true;
    }

    public Context getApplicationContext() {
        return this;
    }

    public android.app.Application getApplication() { return null; }
    public void onStart(android.content.Intent p0, int p1) {}
    public void startForeground(int p0, android.app.Notification p1) {}
    public void startForeground(int p0, android.app.Notification p1, int p2) {}
    public void stopForeground(boolean p0) {}
}
