package androidx.core.view;

import androidx.core.graphics.Insets;

public final class InsetsCompat {
    public static final InsetsCompat NONE = new InsetsCompat(0, 0, 0, 0);

    public final int left;
    public final int top;
    public final int right;
    public final int bottom;

    private InsetsCompat(int left, int top, int right, int bottom) {
        this.left = left;
        this.top = top;
        this.right = right;
        this.bottom = bottom;
    }

    public static InsetsCompat of(int left, int top, int right, int bottom) {
        if (left == 0 && top == 0 && right == 0 && bottom == 0) {
            return NONE;
        }
        return new InsetsCompat(left, top, right, bottom);
    }

    public static InsetsCompat toInsetsCompat(android.view.WindowInsets insets) {
        if (insets == null) {
            return NONE;
        }
        return of(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
    }

    public static InsetsCompat toInsetsCompat(Insets insets) {
        if (insets == null) {
            return NONE;
        }
        return of(insets.left, insets.top, insets.right, insets.bottom);
    }

    public Insets toAndroidXInsets() {
        return Insets.of(left, top, right, bottom);
    }

    @Override
    public boolean equals(Object o) {
        if (this == o) {
            return true;
        }
        if (!(o instanceof InsetsCompat)) {
            return false;
        }
        InsetsCompat other = (InsetsCompat) o;
        return left == other.left && top == other.top && right == other.right && bottom == other.bottom;
    }

    @Override
    public int hashCode() {
        int result = left;
        result = 31 * result + top;
        result = 31 * result + right;
        result = 31 * result + bottom;
        return result;
    }

    @Override
    public String toString() {
        return "InsetsCompat(" + left + "," + top + "," + right + "," + bottom + ")";
    }
}
