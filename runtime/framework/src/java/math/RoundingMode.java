package java.math;

public enum RoundingMode {
    UP, DOWN, CEILING, FLOOR, HALF_UP, HALF_DOWN, HALF_EVEN, UNNECESSARY;

    public static RoundingMode valueOf(int mode) {
        RoundingMode[] all = values();
        if (mode >= 0 && mode < all.length) {
            return all[mode];
        }
        throw new IllegalArgumentException("mode " + mode);
    }
}
