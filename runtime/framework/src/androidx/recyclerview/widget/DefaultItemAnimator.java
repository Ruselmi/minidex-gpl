package androidx.recyclerview.widget;

public class DefaultItemAnimator extends RecyclerView.ItemAnimator {
    public DefaultItemAnimator() {}

    @Override
    public void runPendingAnimations() {}

    @Override
    public void endAnimation(RecyclerView.ViewHolder item) {}

    @Override
    public void endAnimations() {}

    @Override
    public boolean isRunning() {
        return false;
    }
}
