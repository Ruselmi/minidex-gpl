package android.view.animation;

public class Animation {
    public interface AnimationListener {
        void onAnimationStart(Animation animation);

        void onAnimationEnd(Animation animation);

        void onAnimationRepeat(Animation animation);
    }

    private long duration = 300L;
    private android.animation.TimeInterpolator interpolator;
    private AnimationListener listener;
    private boolean started;
    private boolean ended;
    private int repeatCount;

    public Animation() {}

    public void setDuration(long durationMillis) {
        this.duration = durationMillis;
    }

    public long getDuration() {
        return duration;
    }

    public void setStartOffset(long startOffset) {}

    public void setRepeatCount(int repeatCount) {
        this.repeatCount = repeatCount;
    }

    public void setInterpolator(android.animation.TimeInterpolator interpolator) {
        this.interpolator = interpolator;
    }

    public void setInterpolator(android.content.Context context, int resID) {}

    public void setAnimationListener(AnimationListener listener) {
        this.listener = listener;
    }

    public void start() {
        started = true;
        ended = false;
        if (listener != null) {
            listener.onAnimationStart(this);
        }
    }

    public void cancel() {
        started = false;
    }

    public void reset() {
        started = false;
        ended = false;
    }

    public boolean hasStarted() {
        return started;
    }

    public boolean hasEnded() {
        return ended;
    }

    public void setFillAfter(boolean fillAfter) {}

    public void setFillBefore(boolean fillBefore) {}

    public void setFillEnabled(boolean fillEnabled) {}

    public void setZAdjustment(int zAdjustment) {}

    public void scaleCurrentDuration(float scale) {}

    public void setInterpolator(android.view.animation.Interpolator p0) {}
}
