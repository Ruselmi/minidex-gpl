package android.widget;

import android.content.Context;

public class OverScroller {
    private int currX;
    private int currY;
    private int finalX;
    private int finalY;

    public OverScroller(Context context) {}

    public OverScroller(Context context, android.view.animation.Interpolator interpolator) {}

    public void startScroll(int startX, int startY, int dx, int dy) {
        startScroll(startX, startY, dx, dy, 250);
    }

    public void startScroll(int startX, int startY, int dx, int dy, int duration) {
        currX = startX;
        currY = startY;
        finalX = startX + dx;
        finalY = startY + dy;
    }

    public boolean computeScrollOffset() {
        return false;
    }

    public boolean isFinished() {
        return true;
    }

    public int getCurrX() {
        return currX;
    }

    public int getCurrY() {
        return currY;
    }

    public int getFinalX() {
        return finalX;
    }

    public int getFinalY() {
        return finalY;
    }

    public void abortAnimation() {}

    public void forceFinished(boolean finished) {}

    public boolean springBack(int startX, int startY, int minX, int maxX, int minY, int maxY) {
        return false;
    }

    public void fling(int startX, int startY, int velocityX, int velocityY,
            int minX, int maxX, int minY, int maxY) {
        currX = startX;
        currY = startY;
        finalX = startX;
        finalY = startY;
    }

    public void fling(int p0, int p1, int p2, int p3, int p4, int p5, int p6, int p7, int p8, int p9) {}
    public float getCurrVelocity() { return 0.0f; }
}
