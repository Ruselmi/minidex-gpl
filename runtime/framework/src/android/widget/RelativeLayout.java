package android.widget;

import android.content.Context;
import android.view.ViewGroup;

public class RelativeLayout extends ViewGroup {
    public static final int TRUE = -1;
    public static final int ALIGN_PARENT_LEFT = 9;
    public static final int ALIGN_PARENT_TOP = 10;
    public static final int ALIGN_PARENT_RIGHT = 11;
    public static final int ALIGN_PARENT_BOTTOM = 12;
    public static final int CENTER_IN_PARENT = 13;
    public static final int CENTER_HORIZONTAL = 14;
    public static final int CENTER_VERTICAL = 15;
    public static final int BELOW = 8;
    public static final int ABOVE = 2;
    public static final int LEFT_OF = 0;
    public static final int RIGHT_OF = 1;
    public static final int ALIGN_LEFT = 5;
    public static final int ALIGN_RIGHT = 7;
    public static final int ALIGN_TOP = 6;
    public static final int ALIGN_BOTTOM = 4;

    private int gravity;

    public RelativeLayout(Context context) {
        super(context);
    }

    public void addRule(int verb) {}

    public void addRule(int verb, int subject) {}

    public void setGravity(int gravity) {
        this.gravity = gravity;
    }

    public int getGravity() {
        return gravity;
    }

    public static class LayoutParams {
        public LayoutParams(int p0, int p1) {}
        public void addRule(int p0) {}
        public void addRule(int p0, int p1) {}
    }
}
