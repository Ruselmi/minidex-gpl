package android.graphics;

public class PointF {
    public float x;
    public float y;

    public PointF() {}

    public PointF(float x, float y) {
        this.x = x;
        this.y = y;
    }

    public PointF(Point p) {
        if (p != null) {
            this.x = p.x;
            this.y = p.y;
        }
    }

    public void set(float x, float y) {
        this.x = x;
        this.y = y;
    }

    public float length() {
        return (float) Math.sqrt(x * x + y * y);
    }

    public final boolean equals(Object o) {
        if (this == o) {
            return true;
        }
        if (!(o instanceof PointF)) {
            return false;
        }
        PointF p = (PointF) o;
        return x == p.x && y == p.y;
    }

    public int hashCode() {
        return 31 * Float.floatToIntBits(x) + Float.floatToIntBits(y);
    }

    public String toString() {
        return "PointF(" + x + ", " + y + ")";
    }
}
