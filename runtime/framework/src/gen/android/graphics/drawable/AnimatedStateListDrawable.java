package android.graphics.drawable;

public class AnimatedStateListDrawable extends StateListDrawable {
    public AnimatedStateListDrawable() {}

    public void addTransition(int fromId, int toId, Drawable drawable, boolean reversible) {}

    public void addState(int[] stateSet, Drawable drawable, int id) {
        addState(stateSet, drawable);
    }

    public void addState(int[] stateSet, Drawable drawable) {
        super.addState(stateSet, drawable);
    }
}
