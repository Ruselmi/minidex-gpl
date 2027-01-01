package android.content.res;

public class ColorStateList {
    public static int[] EMPTY = new int[0];

    private final int[][] states;
    private final int[] colors;

    public ColorStateList(int[][] states, int[] colors) {
        if (states == null) {
            states = new int[0][];
        }
        if (colors == null) {
            colors = new int[0];
        }
        this.states = states;
        this.colors = colors;
    }

    public static ColorStateList valueOf(int color) {
        return new ColorStateList(new int[][] { EMPTY }, new int[] { color });
    }

    public int getColorForState(int[] stateSet, int defaultColor) {
        if (stateSet == null) {
            stateSet = EMPTY;
        }
        for (int i = 0; i < states.length && i < colors.length; i++) {
            if (matches(states[i], stateSet)) {
                return colors[i];
            }
        }
        return defaultColor;
    }

    public int getDefaultColor() {
        return getColorForState(EMPTY, colors.length > 0 ? colors[0] : 0);
    }

    public boolean isStateful() {
        if (states.length == 0) {
            return false;
        }
        for (int i = 0; i < states.length; i++) {
            if (states[i] != null && states[i].length > 0) {
                return true;
            }
        }
        return false;
    }

    public ColorStateList withAlpha(int alpha) {
        int[] newColors = new int[colors.length];
        for (int i = 0; i < colors.length; i++) {
            int color = colors[i];
            int a = (color >>> 24) * (alpha & 0xff) / 255;
            newColors[i] = (color & 0x00ffffff) | (a << 24);
        }
        return new ColorStateList(states, newColors);
    }

    public int[][] getStates() {
        int[][] copy = new int[states.length][];
        for (int i = 0; i < states.length; i++) {
            int[] src = states[i] != null ? states[i] : EMPTY;
            int[] dst = new int[src.length];
            for (int j = 0; j < src.length; j++) {
                dst[j] = src[j];
            }
            copy[i] = dst;
        }
        return copy;
    }

    public int[] getColors() {
        int[] out = new int[colors.length];
        for (int i = 0; i < out.length; i++) {
            out[i] = colors[i];
        }
        return out;
    }

    public int getChangingConfigurations() {
        return 0;
    }

    public boolean isOpaque() {
        int[] c = getColors();
        for (int i = 0; i < c.length; i++) {
            if ((c[i] >>> 24) != 0xff) {
                return false;
            }
        }
        return true;
    }

    public String toString() {
        return "ColorStateList{" + "states=" + states.length + " colors=" + colors.length + "}";
    }

    private static boolean matches(int[] stateSpec, int[] stateSet) {
        if (stateSpec == null || stateSpec.length == 0) {
            return true;
        }
        for (int i = 0; i < stateSpec.length; i++) {
            int spec = stateSpec[i];
            if (spec == 0) {
                continue;
            }
            boolean found = false;
            for (int j = 0; j < stateSet.length; j++) {
                if (stateSet[j] == spec) {
                    found = true;
                    break;
                }
            }
            if (spec > 0 ? !found : found) {
                return false;
            }
        }
        return true;
    }
}
