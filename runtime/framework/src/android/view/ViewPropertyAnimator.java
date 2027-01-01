package android.view;

public class ViewPropertyAnimator {
    private final View view;
    private long duration = 300L;
    private long startDelay;
    private android.animation.TimeInterpolator interpolator;
    private android.animation.Animator.AnimatorListener listener;

    public ViewPropertyAnimator(View view) {
        this.view = view;
    }

    public ViewPropertyAnimator setDuration(long duration) {
        this.duration = duration;
        return this;
    }

    public long getDuration() {
        return duration;
    }

    public ViewPropertyAnimator setStartDelay(long startDelay) {
        this.startDelay = startDelay;
        return this;
    }

    public long getStartDelay() {
        return startDelay;
    }

    public ViewPropertyAnimator setInterpolator(android.animation.TimeInterpolator interpolator) {
        this.interpolator = interpolator;
        return this;
    }

    public ViewPropertyAnimator setListener(android.animation.Animator.AnimatorListener listener) {
        this.listener = listener;
        return this;
    }

    public ViewPropertyAnimator setUpdateListener(
            android.animation.ValueAnimator.AnimatorUpdateListener listener) {
        return this;
    }

    public ViewPropertyAnimator translationX(float value) {
        if (view != null) {
            view.setTranslationX(value);
        }
        return this;
    }

    public ViewPropertyAnimator translationY(float value) {
        if (view != null) {
            view.setTranslationY(value);
        }
        return this;
    }

    public ViewPropertyAnimator translationZ(float value) {
        if (view != null) {
            view.setTranslationZ(value);
        }
        return this;
    }

    public ViewPropertyAnimator alpha(float value) {
        if (view != null) {
            view.setAlpha(value);
        }
        return this;
    }

    public ViewPropertyAnimator scaleX(float value) {
        if (view != null) {
            view.setScaleX(value);
        }
        return this;
    }

    public ViewPropertyAnimator scaleY(float value) {
        if (view != null) {
            view.setScaleY(value);
        }
        return this;
    }

    public ViewPropertyAnimator rotation(float value) {
        if (view != null) {
            view.setRotation(value);
        }
        return this;
    }

    public ViewPropertyAnimator x(float value) {
        return this;
    }

    public ViewPropertyAnimator y(float value) {
        return this;
    }

    public void start() {
        if (listener != null) {
            android.animation.Animator a = new android.animation.Animator();
            listener.onAnimationStart(a);
            listener.onAnimationEnd(a);
        }
    }

    public void cancel() {}

    public void withStartAction(Runnable runnable) {}

    public void withEndAction(Runnable runnable) {
        if (runnable != null) {
            runnable.run();
        }
    }

    public void withLayer() {}
}
