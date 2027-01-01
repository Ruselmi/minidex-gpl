package android.os;

public class Looper {
    private static Looper mainLooper;
    private static Looper currentLooper;

    private Runnable[] tasks = new Runnable[8];
    private long[] due = new long[8];
    private int head;
    private int tail;
    private boolean looping;

    private Looper() {}

    public static void prepare() {
        currentLooper = new Looper();
    }

    public static void prepareMainLooper() {
        if (mainLooper == null) {
            mainLooper = new Looper();
        }
        currentLooper = mainLooper;
    }

    public static Looper getMainLooper() {
        if (mainLooper == null) {
            mainLooper = new Looper();
        }
        return mainLooper;
    }

    public static Looper myLooper() {
        if (currentLooper == null) {
            return getMainLooper();
        }
        return currentLooper;
    }

    public Thread getThread() {
        return Thread.currentThread();
    }

    public void setMessageLogging(Object printer) {
    }

    public boolean isLooping() {
        return looping;
    }

    boolean post(Runnable r, long delayMillis) {
        if (r == null) {
            return false;
        }
        if (!looping) {
            r.run();
            return true;
        }
        enqueue(r, delayMillis);
        return true;
    }

    private void enqueue(Runnable r, long delayMillis) {
        if (tail == tasks.length) {
            int count = tail - head;
            if (count == 0) {
                head = 0;
                tail = 0;
            } else if (count * 2 <= tasks.length && head > 0) {
                for (int i = 0; i < count; i++) {
                    tasks[i] = tasks[head + i];
                    due[i] = due[head + i];
                }
                head = 0;
                tail = count;
            } else {
                Runnable[] nt = new Runnable[tasks.length * 2];
                long[] nd = new long[tasks.length * 2];
                for (int i = 0; i < count; i++) {
                    nt[i] = tasks[head + i];
                    nd[i] = due[head + i];
                }
                tasks = nt;
                due = nd;
                head = 0;
                tail = count;
            }
        }
        tasks[tail] = r;
        due[tail] = System.currentTimeMillis() + delayMillis;
        tail++;
    }

    public static void loop() {
        Looper looper = currentLooper != null ? currentLooper : getMainLooper();
        looper.runLoop();
    }

    private void runLoop() {
        looping = true;
        while (head < tail) {
            long wait = due[head] - System.currentTimeMillis();
            if (wait > 0) {
                try {
                    Thread.sleep(wait);
                } catch (InterruptedException e) {
                    // keep draining
                }
            }
            Runnable r = tasks[head];
            tasks[head] = null;
            head++;
            if (head == tail) {
                head = 0;
                tail = 0;
            }
            if (r != null) {
                r.run();
            }
        }
        looping = false;
        head = 0;
        tail = 0;
    }

    public void quit() {
        quitSafely();
    }

    public void quitSafely() {
        for (int i = head; i < tail; i++) {
            tasks[i] = null;
        }
        head = 0;
        tail = 0;
    }
}
