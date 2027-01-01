package android.animation;

public class AnimatorSet extends Animator {
    public AnimatorSet() {}

    public void playTogether(Animator... items) {}

    public void playSequentially(Animator... items) {}

    public void start() {}

    public AnimatorSet setDuration(long duration) {
        super.setDuration(duration);
        return this;
    }

    public java.util.ArrayList getChildAnimations() { return null; }
    public android.animation.AnimatorSet.Builder play(android.animation.Animator p0) { return null; }
    public void playTogether(java.util.Collection p0) {}
    public void setInterpolator(android.animation.TimeInterpolator p0) {}
    public static class Builder {
        public android.animation.AnimatorSet.Builder with(android.animation.Animator p0) { return null; }
    }
}
