package android.os;

public class HandlerThread extends Thread {
    private String name;
    private int priority;
    private Looper looper;

    public HandlerThread(String name) {
        this(name, 0);
    }

    public HandlerThread(String name, int priority) {
        this.name = name;
        this.priority = priority;
    }

    public void run() {}

    public Looper getLooper() {
        if (looper == null) {
            looper = Looper.getMainLooper();
        }
        return looper;
    }

    public boolean quit() {
        return true;
    }

    public boolean quitSafely() {
        return true;
    }

    public int getThreadId() {
        return 0;
    }
}
