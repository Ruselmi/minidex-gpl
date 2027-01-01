package android.graphics;

public class RectF {
    public float left;
    public float top;
    public float right;
    public float bottom;

    public RectF() {}

    public RectF(float left, float top, float right, float bottom) {
        this.left = left;
        this.top = top;
        this.right = right;
        this.bottom = bottom;
    }

    public RectF(RectF r) {
        if (r != null) {
            this.left = r.left;
            this.top = r.top;
            this.right = r.right;
            this.bottom = r.bottom;
        }
    }

    public RectF(Rect r) {
        if (r != null) {
            this.left = r.left;
            this.top = r.top;
            this.right = r.right;
            this.bottom = r.bottom;
        }
    }

    public void set(float left, float top, float right, float bottom) {
        this.left = left;
        this.top = top;
        this.right = right;
        this.bottom = bottom;
    }

    public void set(RectF src) {
        if (src != null) {
            this.left = src.left;
            this.top = src.top;
            this.right = src.right;
            this.bottom = src.bottom;
        }
    }

    public void set(Rect src) {
        if (src != null) {
            this.left = src.left;
            this.top = src.top;
            this.right = src.right;
            this.bottom = src.bottom;
        }
    }

    public void setEmpty() {
        left = 0;
        top = 0;
        right = 0;
        bottom = 0;
    }

    public boolean isEmpty() {
        return left >= right || top >= bottom;
    }

    public float width() {
        return right - left;
    }

    public float height() {
        return bottom - top;
    }

    public float centerX() {
        return (left + right) * 0.5f;
    }

    public float centerY() {
        return (top + bottom) * 0.5f;
    }

    public boolean contains(float x, float y) {
        return left < right && top < bottom && x >= left && x < right && y >= top && y < bottom;
    }

    public boolean contains(RectF r) {
        return left < right && top < bottom && left <= r.left && top <= r.top && right >= r.right && bottom >= r.bottom;
    }

    public void offset(float dx, float dy) {
        left += dx;
        top += dy;
        right += dx;
        bottom += dy;
    }

    public void offsetTo(float newLeft, float newTop) {
        right += newLeft - left;
        bottom += newTop - top;
        left = newLeft;
        top = newTop;
    }

    public void inset(float dx, float dy) {
        left += dx;
        top += dy;
        right -= dx;
        bottom -= dy;
    }

    public void union(float x, float y) {
        if (x < left) {
            left = x;
        } else if (x > right) {
            right = x;
        }
        if (y < top) {
            top = y;
        } else if (y > bottom) {
            bottom = y;
        }
    }

    public boolean equals(Object o) {
        if (o instanceof RectF) {
            RectF r = (RectF) o;
            return left == r.left && top == r.top && right == r.right && bottom == r.bottom;
        }
        return false;
    }

    public int hashCode() {
        int result = (int) (left * 31.0f);
        result = 31 * result + (int) (top * 31.0f);
        result = 31 * result + (int) (right * 31.0f);
        result = 31 * result + (int) (bottom * 31.0f);
        return result;
    }

    public String toString() {
        return "RectF(" + left + ", " + top + ", " + right + ", " + bottom + ")";
    }

    public void round(Rect dst) {
        if (dst != null) {
            dst.set((int) (left + 0.5f), (int) (top + 0.5f),
                    (int) (right + 0.5f), (int) (bottom + 0.5f));
        }
    }

    public boolean intersect(android.graphics.RectF p0) { return false; }
    public static boolean intersects(android.graphics.RectF p0, android.graphics.RectF p1) { return false; }
    public void union(android.graphics.RectF p0) {}
}
