package android.animation;

public class ArgbEvaluator implements ObjectAnimator.TypeEvaluator<Integer> {
    public ArgbEvaluator() {}

    public Integer evaluate(float fraction, Integer startValue, Integer endValue) {
        return Integer.valueOf(endValue != null ? endValue.intValue() : 0);
    }
}
