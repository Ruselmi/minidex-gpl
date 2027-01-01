package android.content;

public abstract class BroadcastReceiver {
    public BroadcastReceiver() {}

    public abstract void onReceive(Context context, Intent intent);

    public android.content.BroadcastReceiver.PendingResult goAsync() { return null; }
    public void setResultCode(int p0) {}
    public static class PendingResult {
        public void finish() {}
    }
}
