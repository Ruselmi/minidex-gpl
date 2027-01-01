package android.os;

public final class SystemClock {
    private SystemClock() {}

    public static long uptimeMillis() {
        return 0L;
    }

    public static long elapsedRealtime() {
        return 0L;
    }

    public static long elapsedRealtimeNanos() {
        return 0L;
    }

    public static long currentThreadTimeMillis() {
        return 0L;
    }

    public static void sleep(long ms) {}
}
