package android.view.animation;

import android.animation.TimeInterpolator;

public class DecelerateInterpolator implements Interpolator {
    private float factor = 1.0f;

    public DecelerateInterpolator() {}

    public DecelerateInterpolator(float factor) {
        this.factor = factor;
    }

    public float getInterpolation(float input) {
        float f = input < 0f ? -input : input;
        return 1.0f - (1.0f - f) * (1.0f - f);
    }
}
