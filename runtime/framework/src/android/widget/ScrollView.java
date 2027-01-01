package android.widget;

import android.content.Context;

public class ScrollView extends FrameLayout {
    public static final int FOCUS_UP = 33;
    public static final int FOCUS_DOWN = 130;

    private int scrollX;
    private int scrollY;

    public ScrollView(Context context) {
        super(context);
    }

    public void scrollTo(int x, int y) {
        this.scrollX = x;
        this.scrollY = y;
    }

    public int getScrollX() {
        return scrollX;
    }

    public int getScrollY() {
        return scrollY;
    }

    public void smoothScrollTo(int x, int y) {
        scrollTo(x, y);
    }

    public boolean fullScroll(int direction) {
        scrollTo(0, direction == FOCUS_DOWN ? 10000 : 0);
        return true;
    }

    public boolean arrowScroll(int direction) {
        return true;
    }

    public void setFillViewport(boolean fillViewport) {}
}
