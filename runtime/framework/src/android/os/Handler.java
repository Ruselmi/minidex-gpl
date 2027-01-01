package android.os;

public class Handler {
    public interface Callback {
        boolean handleMessage(Message msg);
    }

    private final Looper looper;
    private final Callback callback;

    public Handler() {
        Looper current = Looper.myLooper();
        this.looper = current != null ? current : Looper.getMainLooper();
        this.callback = null;
    }

    public Handler(Callback callback) {
        Looper current = Looper.myLooper();
        this.looper = current != null ? current : Looper.getMainLooper();
        this.callback = callback;
    }

    public Handler(Looper looper) {
        this.looper = looper != null ? looper : Looper.getMainLooper();
        this.callback = null;
    }

    public Handler(Looper looper, Callback callback) {
        this.looper = looper != null ? looper : Looper.getMainLooper();
        this.callback = callback;
    }

    public void removeMessages(int what) {}

    public void removeMessages(int what, Object object) {}

    public void removeCallbacksAndMessages(Object token, boolean includeSelf) {}

    public boolean sendMessageAtFrontOfQueue(Message msg) {
        return sendMessage(msg);
    }

    public boolean postAtTime(Runnable r, Object token, long uptimeMillis) {
        return looper.post(r, 0);
    }

    public boolean postDelayed(Runnable r, Object token, long delayMillis) {
        return looper.post(r, delayMillis);
    }

    public boolean hasMessages(int what, Object object) {
        return false;
    }

    public String getMessageName(Message message) {
        return "Message";
    }

    public Looper getLooper() {
        return looper;
    }

    public boolean post(Runnable r) {
        return looper.post(r, 0);
    }

    public boolean postDelayed(Runnable r, long delayMillis) {
        return looper.post(r, delayMillis);
    }

    public boolean postAtTime(Runnable r, long uptimeMillis) {
        return looper.post(r, 0);
    }

    public boolean postAtFrontOfQueue(Runnable r) {
        return looper.post(r, 0);
    }

    public void removeCallbacks(Runnable r) {}

    public void removeCallbacks(Runnable r, Object token) {}

    public void removeCallbacksAndMessages(Object token) {}

    public boolean sendMessage(Message msg) {
        if (msg != null) {
            handleMessage(msg);
        }
        return true;
    }

    public boolean sendEmptyMessage(int what) {
        Message m = new Message();
        m.what = what;
        return sendMessage(m);
    }

    public boolean sendEmptyMessageDelayed(int what, long delayMillis) {
        return sendEmptyMessage(what);
    }

    public boolean sendMessageDelayed(Message msg, long delayMillis) {
        return sendMessage(msg);
    }

    public boolean sendMessageAtTime(Message msg, long uptimeMillis) {
        return sendMessage(msg);
    }

    public Message obtainMessage() {
        return new Message();
    }

    public Message obtainMessage(int what) {
        Message m = new Message();
        m.what = what;
        return m;
    }

    public Message obtainMessage(int what, Object obj) {
        Message m = new Message();
        m.what = what;
        m.obj = obj;
        return m;
    }

    public Message obtainMessage(int what, int arg1, int arg2) {
        Message m = new Message();
        m.what = what;
        m.arg1 = arg1;
        m.arg2 = arg2;
        return m;
    }

    public Message obtainMessage(int what, int arg1, int arg2, Object obj) {
        Message m = new Message();
        m.what = what;
        m.arg1 = arg1;
        m.arg2 = arg2;
        m.obj = obj;
        return m;
    }

    public boolean hasMessages(int what) {
        return false;
    }

    public void handleMessage(Message msg) {}

    public static android.os.Handler createAsync(android.os.Looper p0) { return null; }
    public void dispatchMessage(android.os.Message p0) {}
    public boolean sendEmptyMessageAtTime(int p0, long p1) { return false; }
    public java.lang.String toString() { return null; }
}
