package android.view.animation;

import android.animation.TimeInterpolator;

public class LinearInterpolator implements Interpolator {
    public LinearInterpolator() {}

    public float getInterpolation(float input) {
        return input;
    }
}
