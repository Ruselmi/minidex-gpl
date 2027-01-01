package android.view;

public class ViewConfiguration {
    private static final ViewConfiguration INSTANCE = new ViewConfiguration();

    public ViewConfiguration() {}

    public static ViewConfiguration get(android.content.Context context) {
        return INSTANCE;
    }

    public static int getLongPressTimeout() {
        return 500;
    }

    public static int getTapTimeout() {
        return 100;
    }

    public static int getDoubleTapTimeout() {
        return 300;
    }

    public static int getMinimumFlingVelocity() {
        return 50;
    }

    public static int getMaximumFlingVelocity() {
        return 8000;
    }

    public int getScaledTouchSlop() {
        return 8;
    }

    public int getScaledHoverSlop() {
        return 4;
    }

    public int getScaledPagingTouchSlop() {
        return 16;
    }

    public int getScaledWindowTouchSlop() {
        return 16;
    }

    public int getScaledMinimumFlingVelocity() {
        return 50;
    }

    public int getScaledMaximumFlingVelocity() {
        return 8000;
    }

    public float getScaledHorizontalScrollFactor() {
        return 1.0f;
    }

    public float getScaledVerticalScrollFactor() {
        return 1.0f;
    }

    public boolean hasPermanentMenuKey() {
        return false;
    }

    public boolean shouldShowMenuShortcutsWhenKeyboardPresent() {
        return false;
    }

    public int getScaledDoubleTapSlop() {
        return 100;
    }
}
