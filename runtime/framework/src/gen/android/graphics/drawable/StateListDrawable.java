package android.graphics.drawable;

import android.graphics.Canvas;

public class StateListDrawable extends Drawable {
    private int[][] stateSets = new int[4][];
    private Drawable[] drawables = new Drawable[4];
    private int count;
    private int currentIndex = -1;

    public StateListDrawable() {}

    public void addState(int[] stateSet, Drawable drawable) {
        if (drawable == null) {
            return;
        }
        if (count == drawables.length) {
            int[][] nextStates = new int[count * 2][];
            Drawable[] nextDrawables = new Drawable[count * 2];
            for (int i = 0; i < count; i++) {
                nextStates[i] = stateSets[i];
                nextDrawables[i] = drawables[i];
            }
            stateSets = nextStates;
            drawables = nextDrawables;
        }
        stateSets[count] = stateSet != null ? copy(stateSet) : new int[0];
        drawables[count] = drawable;
        count++;
        if (currentIndex < 0) {
            currentIndex = 0;
        }
    }

    public int getStateCount() {
        return count;
    }

    public Drawable getStateDrawable(int index) {
        if (index < 0 || index >= count) {
            return null;
        }
        return drawables[index];
    }

    public int[] getStateSet(int index) {
        if (index < 0 || index >= count) {
            return null;
        }
        return copy(stateSets[index]);
    }

    public int getStateDrawableIndex(int[] stateSet) {
        for (int i = 0; i < count; i++) {
            if (matches(stateSets[i], stateSet)) {
                return i;
            }
        }
        return -1;
    }

    public boolean selectDrawable(int index) {
        if (index == currentIndex) {
            return false;
        }
        if (index >= 0 && index < count) {
            currentIndex = index;
        } else {
            currentIndex = -1;
        }
        return true;
    }

    @Override
    public Drawable getCurrent() {
        if (currentIndex < 0 || currentIndex >= count) {
            return null;
        }
        return drawables[currentIndex];
    }

    @Override
    public boolean isStateful() {
        return true;
    }

    @Override
    public boolean setState(int[] stateSet) {
        int best = -1;
        for (int i = 0; i < count; i++) {
            if (matches(stateSets[i], stateSet)) {
                best = i;
            }
        }
        boolean changed = best != currentIndex;
        if (changed) {
            currentIndex = best;
        }
        return changed || super.setState(stateSet);
    }

    @Override
    public void draw(Canvas canvas) {
        Drawable current = getCurrent();
        if (current != null) {
            current.draw(canvas);
        }
    }

    @Override
    public void setAlpha(int alpha) {
        for (int i = 0; i < count; i++) {
            drawables[i].setAlpha(alpha);
        }
    }

    @Override
    public void setColorFilter(android.graphics.ColorFilter colorFilter) {
        for (int i = 0; i < count; i++) {
            drawables[i].setColorFilter(colorFilter);
        }
    }

    @Override
    public int getIntrinsicWidth() {
        Drawable current = getCurrent();
        return current != null ? current.getIntrinsicWidth() : -1;
    }

    @Override
    public int getIntrinsicHeight() {
        Drawable current = getCurrent();
        return current != null ? current.getIntrinsicHeight() : -1;
    }

    @Override
    public int getOpacity() {
        Drawable current = getCurrent();
        return current != null ? current.getOpacity() : android.graphics.PixelFormat.TRANSPARENT;
    }

    @Override
    public Drawable mutate() {
        return this;
    }

    private static boolean matches(int[] spec, int[] state) {
        if (state == null) {
            state = new int[0];
        }
        for (int i = 0; i < spec.length; i++) {
            boolean found = false;
            for (int j = 0; j < state.length; j++) {
                if (state[j] == spec[i]) {
                    found = true;
                    break;
                }
            }
            if (!found) {
                return false;
            }
        }
        return true;
    }

    private static int[] copy(int[] source) {
        if (source == null) {
            return new int[0];
        }
        int[] out = new int[source.length];
        for (int i = 0; i < out.length; i++) {
            out[i] = source[i];
        }
        return out;
    }
}
