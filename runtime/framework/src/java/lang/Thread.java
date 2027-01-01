package java.lang;

public class Thread {
    public Thread() {}

    public Thread(Runnable target) {}

    public Thread(String name) {}

    public static native Thread currentThread();

    public static native void sleep(long millis) throws InterruptedException;

    public static native void sleep(long millis, int nanos) throws InterruptedException;

    public static native void yield();

    public static native boolean interrupted();

    public native void start();

    public native void run();

    public native void join() throws InterruptedException;

    public native void join(long millis) throws InterruptedException;

    public native boolean isAlive();

    public native void interrupt();

    public native String getName();

    public native void setName(String name);

    public native long getId();

    public interface UncaughtExceptionHandler {
        void uncaughtException(Thread t, Throwable e);
    }
}
