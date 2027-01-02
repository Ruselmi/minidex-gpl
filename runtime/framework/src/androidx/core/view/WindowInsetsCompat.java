package androidx.core.view;

import android.view.WindowInsets;
import androidx.core.graphics.Insets;

public class WindowInsetsCompat {
    public static final WindowInsetsCompat CONSUMED = new WindowInsetsCompat(0, 0, 0, 0, true);

    private final int left;
    private final int top;
    private final int right;
    private final int bottom;
    private final boolean consumed;

    public WindowInsetsCompat(WindowInsets insets) {
        this(insets == null ? 0 : insets.getSystemWindowInsetLeft(),
                insets == null ? 0 : insets.getSystemWindowInsetTop(),
                insets == null ? 0 : insets.getSystemWindowInsetRight(),
                insets == null ? 0 : insets.getSystemWindowInsetBottom(),
                insets == null);
    }

    public WindowInsetsCompat(WindowInsetsCompat other) {
        this(other == null ? 0 : other.left,
                other == null ? 0 : other.top,
                other == null ? 0 : other.right,
                other == null ? 0 : other.bottom,
                other == null ? true : other.consumed);
    }

    private WindowInsetsCompat(int left, int top, int right, int bottom, boolean consumed) {
        this.left = left;
        this.top = top;
        this.right = right;
        this.bottom = bottom;
        this.consumed = consumed;
    }

    public static WindowInsetsCompat toWindowInsetsCompat(WindowInsets insets) {
        return new WindowInsetsCompat(insets);
    }

    public static WindowInsetsCompat toWindowInsetsCompat(WindowInsetsCompat insets) {
        return insets == null ? CONSUMED : new WindowInsetsCompat(insets);
    }

    public WindowInsets toWindowInsets() {
        return new WindowInsets(left, top, right, bottom);
    }

    public int getSystemWindowInsetLeft() {
        return left;
    }

    public int getSystemWindowInsetTop() {
        return top;
    }

    public int getSystemWindowInsetRight() {
        return right;
    }

    public int getSystemWindowInsetBottom() {
        return bottom;
    }

    public int getStableInsetLeft() {
        return left;
    }

    public int getStableInsetTop() {
        return top;
    }

    public int getStableInsetRight() {
        return right;
    }

    public int getStableInsetBottom() {
        return bottom;
    }

    public Insets getInsets(int type) {
        return Insets.of(left, top, right, bottom);
    }

    public Insets getInsetsIgnoringVisibility(int type) {
        return Insets.of(left, top, right, bottom);
    }

    public boolean isConsumed() {
        return consumed;
    }

    public boolean isVisible(int type) {
        return !consumed;
    }

    public WindowInsetsCompat consumeSystemWindowInsets() {
        return new WindowInsetsCompat(left, top, right, bottom, true);
    }

    public WindowInsetsCompat replaceSystemWindowInsets(int left, int top, int right, int bottom) {
        return new WindowInsetsCompat(left, top, right, bottom, consumed);
    }

    @Override
    public boolean equals(Object o) {
        if (this == o) {
            return true;
        }
        if (!(o instanceof WindowInsetsCompat)) {
            return false;
        }
        WindowInsetsCompat other = (WindowInsetsCompat) o;
        return left == other.left && top == other.top && right == other.right
                && bottom == other.bottom && consumed == other.consumed;
    }

    @Override
    public int hashCode() {
        int result = left;
        result = 31 * result + top;
        result = 31 * result + right;
        result = 31 * result + bottom;
        result = 31 * result + (consumed ? 1 : 0);
        return result;
    }

    @Override
    public String toString() {
        return "WindowInsetsCompat(" + left + "," + top + "," + right + "," + bottom + ")";
    }
}
