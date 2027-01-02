package androidx.lifecycle;

public abstract class ViewModel {
    private boolean cleared;

    public ViewModel() {
    }

    protected void onCleared() {
    }

    public void clear() {
        if (!cleared) {
            cleared = true;
            onCleared();
        }
    }

    public boolean isCleared() {
        return cleared;
    }
}
