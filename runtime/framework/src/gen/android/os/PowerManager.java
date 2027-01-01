package android.os;

public class PowerManager {
    public boolean isInteractive() { return false; }
    public boolean isPowerSaveMode() { return false; }
    public boolean isScreenOn() { return false; }
    public android.os.PowerManager.WakeLock newWakeLock(int p0, java.lang.String p1) { return null; }
    public static class WakeLock {
        public void acquire() {}
        public void acquire(long p0) {}
        public boolean isHeld() { return false; }
        public void release() {}
        public void setReferenceCounted(boolean p0) {}
    }
}
