package android.animation;

public class ValueAnimator {
    public static final int INFINITE = -1;
    public static final int RESTART = 1;
    public static final int REVERSE = 2;

    public interface AnimatorUpdateListener {
        void onAnimationUpdate(ValueAnimator animation);
    }

    private long duration = 300L;
    private long startDelay;
    private long currentPlayTime;
    private int repeatCount;
    private int repeatMode = RESTART;
    private TimeInterpolator interpolator;
    private AnimatorUpdateListener[] listeners = new AnimatorUpdateListener[4];
    private int listenerCount;
    private Object animatedValue;
    private int[] intValues;
    private float[] floatValues;
    private boolean running;
    private boolean started;
    private float animatedFraction;

    public ValueAnimator() {}

    public static ValueAnimator ofInt(int... values) {
        ValueAnimator a = new ValueAnimator();
        a.intValues = values;
        if (values != null && values.length > 0) {
            a.animatedValue = Integer.valueOf(values[0]);
        }
        return a;
    }

    public static ValueAnimator ofFloat(float... values) {
        ValueAnimator a = new ValueAnimator();
        a.floatValues = values;
        if (values != null && values.length > 0) {
            a.animatedValue = Float.valueOf(values[0]);
        }
        return a;
    }

    public static ValueAnimator ofArgb(int... values) {
        return ofInt(values);
    }

    public void setDuration(long duration) {
        this.duration = duration;
    }

    public long getDuration() {
        return duration;
    }

    public void setStartDelay(long startDelay) {
        this.startDelay = startDelay;
    }

    public long getStartDelay() {
        return startDelay;
    }

    public void setRepeatCount(int value) {
        this.repeatCount = value;
    }

    public int getRepeatCount() {
        return repeatCount;
    }

    public void setRepeatMode(int value) {
        this.repeatMode = value;
    }

    public int getRepeatMode() {
        return repeatMode;
    }

    public void setInterpolator(TimeInterpolator value) {
        this.interpolator = value;
    }

    public TimeInterpolator getInterpolator() {
        return interpolator;
    }

    public void addUpdateListener(AnimatorUpdateListener listener) {
        if (listener == null) {
            return;
        }
        if (listenerCount == listeners.length) {
            AnimatorUpdateListener[] next = new AnimatorUpdateListener[listenerCount * 2];
            for (int i = 0; i < listenerCount; i++) {
                next[i] = listeners[i];
            }
            listeners = next;
        }
        listeners[listenerCount] = listener;
        listenerCount++;
    }

    public void removeUpdateListener(AnimatorUpdateListener listener) {
        for (int i = 0; i < listenerCount; i++) {
            if (listeners[i] == listener) {
                for (int j = i; j < listenerCount - 1; j++) {
                    listeners[j] = listeners[j + 1];
                }
                listeners[listenerCount - 1] = null;
                listenerCount--;
                return;
            }
        }
    }

    public void removeAllUpdateListeners() {
        for (int i = 0; i < listenerCount; i++) {
            listeners[i] = null;
        }
        listenerCount = 0;
    }

    public void start() {
        started = true;
        running = false;
        animatedFraction = 1.0f;
        currentPlayTime = duration;
        if (intValues != null && intValues.length > 0) {
            animatedValue = Integer.valueOf(intValues[intValues.length - 1]);
        }
        if (floatValues != null && floatValues.length > 0) {
            animatedValue = Float.valueOf(floatValues[floatValues.length - 1]);
        }
        for (int i = 0; i < listenerCount; i++) {
            AnimatorUpdateListener listener = listeners[i];
            if (listener != null) {
                listener.onAnimationUpdate(this);
            }
        }
    }

    public void start(long delay) {
        startDelay = delay;
        start();
    }

    public void cancel() {
        running = false;
        started = false;
    }

    public void end() {
        running = false;
        started = false;
    }

    public boolean isRunning() {
        return running;
    }

    public boolean isStarted() {
        return started;
    }

    public Object getAnimatedValue() {
        return animatedValue;
    }

    public Object getAnimatedValue(String propertyName) {
        return animatedValue;
    }

    public float getAnimatedFraction() {
        return animatedFraction;
    }

    public long getCurrentPlayTime() {
        return currentPlayTime;
    }

    public void setCurrentPlayTime(long playTime) {
        this.currentPlayTime = playTime;
    }

    public android.animation.PropertyValuesHolder[] getValues() { return null; }
    public void resume() {}
    public void reverse() {}
    public void setEvaluator(android.animation.TypeEvaluator p0) {}
    public void setFloatValues(float[] p0) {}
    public void setIntValues(int[] p0) {}
    public void setValues(android.animation.PropertyValuesHolder[] p0) {}
}
