package android.view.animation;

import android.animation.TimeInterpolator;

public class AccelerateInterpolator implements Interpolator {
    private float factor = 1.0f;

    public AccelerateInterpolator() {}

    public AccelerateInterpolator(float factor) {
        this.factor = factor;
    }

    public float getInterpolation(float input) {
        return input * input;
    }
}
