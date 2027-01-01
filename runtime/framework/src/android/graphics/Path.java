package android.graphics;

public class Path {
    private boolean empty = true;

    public Path() {}

    public void reset() {
        empty = true;
    }

    public void rewind() {
        empty = true;
    }

    public void moveTo(float x, float y) {
        empty = false;
    }

    public void lineTo(float x, float y) {
        empty = false;
    }

    public void quadTo(float x1, float y1, float x2, float y2) {
        empty = false;
    }

    public void cubicTo(float x1, float y1, float x2, float y2, float x3, float y3) {
        empty = false;
    }

    public void close() {}

    public void addRect(RectF rect, int direction) {
        if (rect != null) {
            empty = false;
        }
    }

    public void addRect(float left, float top, float right, float bottom, int direction) {
        empty = false;
    }

    public void addCircle(float x, float y, float radius, int direction) {
        empty = false;
    }

    public void addRoundRect(RectF rect, float rx, float ry, int direction) {
        if (rect != null) {
            empty = false;
        }
    }

    public boolean isEmpty() {
        return empty;
    }

    public boolean isRect(RectF rect) {
        return false;
    }

    public Path(android.graphics.Path p0) {}
    public void addCircle(float p0, float p1, float p2, android.graphics.Path.Direction p3) {}
    public void addOval(android.graphics.RectF p0, android.graphics.Path.Direction p1) {}
    public void addPath(android.graphics.Path p0) {}
    public void addPath(android.graphics.Path p0, android.graphics.Matrix p1) {}
    public void addRect(android.graphics.RectF p0, android.graphics.Path.Direction p1) {}
    public void addRoundRect(android.graphics.RectF p0, float p1, float p2, android.graphics.Path.Direction p3) {}
    public void arcTo(android.graphics.RectF p0, float p1, float p2) {}
    public void arcTo(android.graphics.RectF p0, float p1, float p2, boolean p3) {}
    public void computeBounds(android.graphics.RectF p0, boolean p1) {}
    public boolean isConvex() { return false; }
    public void offset(float p0, float p1) {}
    public boolean op(android.graphics.Path p0, android.graphics.Path.Op p1) { return false; }
    public boolean op(android.graphics.Path p0, android.graphics.Path p1, android.graphics.Path.Op p2) { return false; }
    public void rCubicTo(float p0, float p1, float p2, float p3, float p4, float p5) {}
    public void rLineTo(float p0, float p1) {}
    public void rMoveTo(float p0, float p1) {}
    public void rQuadTo(float p0, float p1, float p2, float p3) {}
    public void setFillType(android.graphics.Path.FillType p0) {}
    public void transform(android.graphics.Matrix p0) {}
    public static class Direction {
    }
    public static class FillType {
    }
    public static class Op {
    }
}
