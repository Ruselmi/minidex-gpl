package android.view;

public class Gravity {
    public static final int NO_GRAVITY = 0x0000;
    public static final int TOP = 0x0030;
    public static final int BOTTOM = 0x0050;
    public static final int LEFT = 0x0003;
    public static final int RIGHT = 0x0005;
    public static final int START = 0x00800003;
    public static final int END = 0x00800005;
    public static final int CENTER_VERTICAL = 0x0010;
    public static final int CENTER_HORIZONTAL = 0x0001;
    public static final int CENTER = 0x0011;
    public static final int FILL_VERTICAL = 0x0070;
    public static final int FILL_HORIZONTAL = 0x0007;
    public static final int FILL = 0x0077;
    public static final int RELATIVE_LAYOUT_DIRECTION = 0x00800000;

    public Gravity() {}

    public static int getAbsoluteGravity(int gravity, int layoutDirection) {
        return gravity & ~RELATIVE_LAYOUT_DIRECTION;
    }

    public static void apply(int p0, int p1, int p2, android.graphics.Rect p3, int p4, int p5, android.graphics.Rect p6, int p7) {}
    public static void apply(int p0, int p1, int p2, android.graphics.Rect p3, android.graphics.Rect p4) {}
    public static void apply(int p0, int p1, int p2, android.graphics.Rect p3, android.graphics.Rect p4, int p5) {}
    public static void applyDisplay(int p0, android.graphics.Rect p1, android.graphics.Rect p2, int p3) {}
}
