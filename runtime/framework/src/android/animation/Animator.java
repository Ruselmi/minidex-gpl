package android.animation;

public class Animator {
    public interface AnimatorListener {
        void onAnimationStart(Animator animation);

        void onAnimationEnd(Animator animation);

        void onAnimationCancel(Animator animation);

        void onAnimationRepeat(Animator animation);
    }

    public interface AnimatorPauseListener {
        void onAnimationPause(Animator animation);

        void onAnimationResume(Animator animation);
    }

    private long duration = 300L;
    private long startDelay;
    private TimeInterpolator interpolator;
    private boolean started;

    public Animator() {}

    public void start() {
        started = true;
    }

    public void cancel() {
        started = false;
    }

    public void end() {
        started = false;
    }

    public boolean isStarted() {
        return started;
    }

    public boolean isRunning() {
        return started;
    }

    public Animator setDuration(long duration) {
        this.duration = duration;
        return this;
    }

    public long getDuration() {
        return duration;
    }

    public Animator setStartDelay(long startDelay) {
        this.startDelay = startDelay;
        return this;
    }

    public long getStartDelay() {
        return startDelay;
    }

    public void setInterpolator(TimeInterpolator interpolator) {
        this.interpolator = interpolator;
    }

    public TimeInterpolator getInterpolator() {
        return interpolator;
    }

    public void addListener(AnimatorListener listener) {}

    public void removeListener(AnimatorListener listener) {}

    public void removeAllListeners() {}

    public void addPauseListener(AnimatorPauseListener listener) {}

    public void removePauseListener(AnimatorPauseListener listener) {}

    public boolean isPaused() { return false; }
    public void pause() {}
    public void resume() {}
    public void setTarget(java.lang.Object p0) {}
}
