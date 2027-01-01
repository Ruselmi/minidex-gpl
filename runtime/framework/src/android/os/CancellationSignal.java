package android.os;

public final class CancellationSignal {
    private boolean canceled;

    public CancellationSignal() {}

    public boolean isCanceled() {
        return canceled;
    }

    public void throwIfCanceled() {}

    public void cancel() {
        canceled = true;
    }

    public void setOnCancelListener(OnCancelListener listener) {}

    public interface OnCancelListener {
        void onCancel();
    }
}
