package android.content;

public class IntentSender {
    public IntentSender() {}

    public void sendIntent(android.content.Context context, int code, Intent intent,
            IntentSender.OnFinished onFinished, android.os.Handler handler) {}

    public interface OnFinished {
        void onSendFinished(IntentSender sender, Intent intent, int resultCode, String resultData,
                android.os.Bundle resultExtras);
    }

    public static class SendIntentException {
    }
}
