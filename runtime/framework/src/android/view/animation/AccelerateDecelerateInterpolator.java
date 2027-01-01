package android.view.animation;

import android.animation.TimeInterpolator;

public class AccelerateDecelerateInterpolator implements Interpolator {
    public AccelerateDecelerateInterpolator() {}

    public float getInterpolation(float input) {
        return input * input * (3.0f - 2.0f * input);
    }
}
