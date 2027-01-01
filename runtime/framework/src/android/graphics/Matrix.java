package android.graphics;

public class Matrix {
    public static final class ScaleToFit {
        public static final ScaleToFit CENTER = new ScaleToFit();
        public static final ScaleToFit START = new ScaleToFit();
        public static final ScaleToFit END = new ScaleToFit();
        public static final ScaleToFit FILL = new ScaleToFit();

        private ScaleToFit() {}
    }

    private final float[] values = new float[] {
        1f, 0f, 0f,
        0f, 1f, 0f,
        0f, 0f, 1f
    };

    public Matrix() {}

    public Matrix(Matrix src) {
        if (src != null) {
            System.arraycopy(src.values, 0, values, 0, values.length);
        }
    }

    public void set(Matrix src) {
        if (src != null) {
            System.arraycopy(src.values, 0, values, 0, values.length);
        }
    }

    public void reset() {
        values[0] = 1f; values[1] = 0f; values[2] = 0f;
        values[3] = 0f; values[4] = 1f; values[5] = 0f;
        values[6] = 0f; values[7] = 0f; values[8] = 1f;
    }

    public void setTranslate(float dx, float dy) {
        reset();
        values[2] = dx;
        values[5] = dy;
    }

    public void setScale(float sx, float sy) {
        reset();
        values[0] = sx;
        values[4] = sy;
    }

    public void setRotate(float degrees) {
        reset();
        double rad = Math.toRadians(degrees);
        float cos = (float) Math.cos(rad);
        float sin = (float) Math.sin(rad);
        values[0] = cos;
        values[1] = -sin;
        values[3] = sin;
        values[4] = cos;
    }

    public void postTranslate(float dx, float dy) {
        values[2] += dx;
        values[5] += dy;
    }

    public void postScale(float sx, float sy) {
        values[0] *= sx;
        values[1] *= sx;
        values[3] *= sy;
        values[4] *= sy;
    }

    public void preTranslate(float dx, float dy) {
        postTranslate(dx, dy);
    }

    public void preScale(float sx, float sy) {
        postScale(sx, sy);
    }

    public void mapPoints(float[] pts) {
        if (pts == null) {
            return;
        }
        for (int i = 0; i + 1 < pts.length; i += 2) {
            float x = pts[i];
            float y = pts[i + 1];
            pts[i] = values[0] * x + values[1] * y + values[2];
            pts[i + 1] = values[3] * x + values[4] * y + values[5];
        }
    }

    public void mapRect(RectF rect) {
        if (rect == null) {
            return;
        }
        float[] pts = new float[] { rect.left, rect.top, rect.right, rect.bottom };
        mapPoints(pts);
        rect.left = Math.min(pts[0], pts[2]);
        rect.top = Math.min(pts[1], pts[3]);
        rect.right = Math.max(pts[0], pts[2]);
        rect.bottom = Math.max(pts[1], pts[3]);
    }

    public boolean invert(Matrix inverse) {
        if (inverse == null) {
            return false;
        }
        inverse.set(this);
        return true;
    }

    public boolean isIdentity() {
        return values[0] == 1f && values[1] == 0f && values[2] == 0f
                && values[3] == 0f && values[4] == 1f && values[5] == 0f
                && values[6] == 0f && values[7] == 0f && values[8] == 1f;
    }

    public float[] getValues(float[] valuesOut) {
        if (valuesOut == null || valuesOut.length < 9) {
            valuesOut = new float[9];
        }
        System.arraycopy(values, 0, valuesOut, 0, 9);
        return valuesOut;
    }

    public void setValues(float[] valuesIn) {
        if (valuesIn != null && valuesIn.length >= 9) {
            System.arraycopy(valuesIn, 0, values, 0, 9);
        }
    }

    public String toString() {
        return "Matrix(" + values[0] + "," + values[1] + "," + values[2] + ")";
    }

    public void mapVectors(float[] p0) {}
    public boolean postConcat(android.graphics.Matrix p0) { return false; }
    public boolean postRotate(float p0, float p1, float p2) { return false; }
    public boolean postScale(float p0, float p1, float p2, float p3) { return false; }
    public boolean preConcat(android.graphics.Matrix p0) { return false; }
    public boolean preRotate(float p0) { return false; }
    public boolean setRectToRect(android.graphics.RectF p0, android.graphics.RectF p1, android.graphics.Matrix.ScaleToFit p2) { return false; }
    public void setScale(float p0, float p1, float p2, float p3) {}
    public java.lang.String toShortString() { return null; }
}
