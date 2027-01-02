package android.graphics;

public class Path {
    private float[] px = new float[16];
    private float[] py = new float[16];
    private boolean[] start = new boolean[16];
    private boolean[] closed = new boolean[16];
    private int count;
    private float lastX;
    private float lastY;
    private float minX;
    private float minY;
    private float maxX;
    private float maxY;
    private boolean hasBounds;

    public Path() {}

    public Path(android.graphics.Path src) {
        if (src != null) {
            set(src);
        }
    }

    public void set(Path src) {
        if (src == null) {
            reset();
            return;
        }
        px = new float[src.px.length];
        py = new float[src.py.length];
        start = new boolean[src.start.length];
        closed = new boolean[src.closed.length];
        for (int i = 0; i < src.count; i++) {
            px[i] = src.px[i];
            py[i] = src.py[i];
            start[i] = src.start[i];
            closed[i] = src.closed[i];
        }
        count = src.count;
        lastX = src.lastX;
        lastY = src.lastY;
        minX = src.minX;
        minY = src.minY;
        maxX = src.maxX;
        maxY = src.maxY;
        hasBounds = src.hasBounds;
    }

    private void ensureCapacity(int needed) {
        if (px.length >= needed) {
            return;
        }
        int size = px.length;
        while (size < needed) {
            size *= 2;
        }
        float[] npx = new float[size];
        float[] npy = new float[size];
        boolean[] nstart = new boolean[size];
        boolean[] nclosed = new boolean[size];
        for (int i = 0; i < count; i++) {
            npx[i] = px[i];
            npy[i] = py[i];
            nstart[i] = start[i];
            nclosed[i] = closed[i];
        }
        px = npx;
        py = npy;
        start = nstart;
        closed = nclosed;
    }

    private void addPoint(float x, float y, boolean isStart) {
        ensureCapacity(count + 1);
        px[count] = x;
        py[count] = y;
        start[count] = isStart;
        closed[count] = false;
        if (!hasBounds) {
            minX = x;
            minY = y;
            maxX = x;
            maxY = y;
            hasBounds = true;
        } else {
            if (x < minX) minX = x;
            if (x > maxX) maxX = x;
            if (y < minY) minY = y;
            if (y > maxY) maxY = y;
        }
        count++;
    }

    public void reset() {
        count = 0;
        hasBounds = false;
        lastX = 0f;
        lastY = 0f;
    }

    public void rewind() {
        reset();
    }

    private void ensureStarted() {
        if (count == 0) {
            addPoint(lastX, lastY, true);
        }
    }

    public void moveTo(float x, float y) {
        addPoint(x, y, true);
        lastX = x;
        lastY = y;
    }

    public void rMoveTo(float dx, float dy) {
        moveTo(lastX + dx, lastY + dy);
    }

    public void lineTo(float x, float y) {
        ensureStarted();
        addPoint(x, y, false);
        lastX = x;
        lastY = y;
    }

    public void rLineTo(float dx, float dy) {
        lineTo(lastX + dx, lastY + dy);
    }

    public void quadTo(float x1, float y1, float x2, float y2) {
        float x0 = lastX;
        float y0 = lastY;
        float prevX = x0;
        float prevY = y0;
        int steps = 8;
        for (int i = 1; i <= steps; i++) {
            float t = (float) i / steps;
            float u = 1f - t;
            float x = u * u * x0 + 2f * u * t * x1 + t * t * x2;
            float y = u * u * y0 + 2f * u * t * y1 + t * t * y2;
            lineTo(x, y);
            prevX = x;
            prevY = y;
        }
        lastX = x2;
        lastY = y2;
    }

    public void rQuadTo(float dx1, float dy1, float dx2, float dy2) {
        quadTo(lastX + dx1, lastY + dy1, lastX + dx2, lastY + dy2);
    }

    public void cubicTo(float x1, float y1, float x2, float y2, float x3, float y3) {
        float x0 = lastX;
        float y0 = lastY;
        int steps = 12;
        for (int i = 1; i <= steps; i++) {
            float t = (float) i / steps;
            float u = 1f - t;
            float x = u * u * u * x0 + 3f * u * u * t * x1 + 3f * u * t * t * x2 + t * t * t * x3;
            float y = u * u * u * y0 + 3f * u * u * t * y1 + 3f * u * t * t * y2 + t * t * t * y3;
            lineTo(x, y);
        }
        lastX = x3;
        lastY = y3;
    }

    public void rCubicTo(float dx1, float dy1, float dx2, float dy2, float dx3, float dy3) {
        cubicTo(lastX + dx1, lastY + dy1, lastX + dx2, lastY + dy2, lastX + dx3, lastY + dy3);
    }

    public void close() {
        for (int i = count - 1; i >= 0; i--) {
            if (start[i]) {
                closed[i] = true;
                lastX = px[i];
                lastY = py[i];
                return;
            }
        }
    }

    public void addRect(RectF rect, int direction) {
        if (rect != null) {
            addRect(rect.left, rect.top, rect.right, rect.bottom, direction);
        }
    }

    public void addRect(RectF rect, Direction direction) {
        if (rect != null) {
            addRect(rect.left, rect.top, rect.right, rect.bottom, 0);
        }
    }

    public void addRect(float left, float top, float right, float bottom, int direction) {
        float l = left < right ? left : right;
        float r = left < right ? right : left;
        float t = top < bottom ? top : bottom;
        float b = top < bottom ? bottom : top;
        moveTo(l, t);
        lineTo(r, t);
        lineTo(r, b);
        lineTo(l, b);
        close();
    }

    public void addCircle(float x, float y, float radius, int direction) {
        addOval(x - radius, y - radius, x + radius, y + radius);
    }

    public void addCircle(float x, float y, float radius, Direction direction) {
        addCircle(x, y, radius, 0);
    }

    public void addOval(RectF oval, Direction direction) {
        if (oval != null) {
            addOval(oval.left, oval.top, oval.right, oval.bottom);
        }
    }

    private static final float[] UNIT_COS = new float[] {
        1.0000f, 0.9808f, 0.9239f, 0.8315f, 0.7071f, 0.5556f, 0.3827f, 0.1951f,
        0.0000f, -0.1951f, -0.3827f, -0.5556f, -0.7071f, -0.8315f, -0.9239f, -0.9808f,
        -1.0000f, -0.9808f, -0.9239f, -0.8315f, -0.7071f, -0.5556f, -0.3827f, -0.1951f,
        0.0000f, 0.1951f, 0.3827f, 0.5556f, 0.7071f, 0.8315f, 0.9239f, 0.9808f,
        1.0000f
    };
    private static final float[] UNIT_SIN = new float[] {
        0.0000f, 0.1951f, 0.3827f, 0.5556f, 0.7071f, 0.8315f, 0.9239f, 0.9808f,
        1.0000f, 0.9808f, 0.9239f, 0.8315f, 0.7071f, 0.5556f, 0.3827f, 0.1951f,
        0.0000f, -0.1951f, -0.3827f, -0.5556f, -0.7071f, -0.8315f, -0.9239f, -0.9808f,
        -1.0000f, -0.9808f, -0.9239f, -0.8315f, -0.7071f, -0.5556f, -0.3827f, -0.1951f,
        0.0000f
    };

    private void addOval(float left, float top, float right, float bottom) {
        float l = left < right ? left : right;
        float r = left < right ? right : left;
        float t = top < bottom ? top : bottom;
        float b = top < bottom ? bottom : top;
        float cx = (l + r) * 0.5f;
        float cy = (t + b) * 0.5f;
        float rx = (r - l) * 0.5f;
        float ry = (b - t) * 0.5f;
        int steps = 32;
        moveTo(cx + rx, cy);
        for (int i = 1; i <= steps; i++) {
            float x = cx + UNIT_COS[i] * rx;
            float y = cy + UNIT_SIN[i] * ry;
            lineTo(x, y);
        }
        close();
    }

    public void addRoundRect(RectF rect, float rx, float ry, int direction) {
        if (rect != null) {
            addRect(rect, direction);
        }
    }

    public void addRoundRect(RectF rect, float rx, float ry, Direction direction) {
        if (rect != null) {
            addRect(rect, 0);
        }
    }

    public void addPath(Path src) {
        if (src == null) {
            return;
        }
        for (int i = 0; i < src.count; i++) {
            addPoint(src.px[i], src.py[i], src.start[i]);
            if (src.start[i]) {
                closed[count - 1] = src.closed[i];
            }
        }
        lastX = src.lastX;
        lastY = src.lastY;
    }

    public void addPath(Path src, Matrix matrix) {
        if (src == null) {
            return;
        }
        Path copy = new Path(src);
        if (matrix != null) {
            copy.transform(matrix);
        }
        addPath(copy);
    }

    public void addPath(Path src, float dx, float dy) {
        if (src == null) {
            return;
        }
        Path copy = new Path(src);
        copy.offset(dx, dy);
        addPath(copy);
    }

    public void arcTo(RectF oval, float startAngle, float sweepAngle) {
        if (oval == null) {
            return;
        }
        float cx = (oval.left + oval.right) * 0.5f;
        float cy = (oval.top + oval.bottom) * 0.5f;
        float rx = (oval.right - oval.left) * 0.5f;
        float ry = (oval.bottom - oval.top) * 0.5f;
        int steps = 32;
        for (int i = 0; i <= steps; i++) {
            float angle = startAngle + sweepAngle * ((float) i / steps);
            int idx = (int) (angle / 11.25f) % 32;
            if (idx < 0) {
                idx += 32;
            }
            float x = cx + UNIT_COS[idx] * rx;
            float y = cy + UNIT_SIN[idx] * ry;
            if (i == 0 && count == 0) {
                moveTo(x, y);
            } else {
                lineTo(x, y);
            }
        }
    }

    public void arcTo(RectF oval, float startAngle, float sweepAngle, boolean forceMoveTo) {
        if (forceMoveTo) {
            moveTo(oval == null ? 0f : oval.left, oval == null ? 0f : oval.top);
        }
        arcTo(oval, startAngle, sweepAngle);
    }

    public void computeBounds(RectF bounds, boolean exact) {
        if (bounds == null) {
            return;
        }
        if (!hasBounds || count == 0) {
            bounds.set(0f, 0f, 0f, 0f);
        } else {
            bounds.set(minX, minY, maxX, maxY);
        }
    }

    public boolean isEmpty() {
        return count == 0;
    }

    public boolean isConvex() {
        return false;
    }

    public boolean isRect(RectF rect) {
        if (count != 4 || !hasBounds) {
            return false;
        }
        if (!start[0] || start[1] || start[2] || start[3]) {
            return false;
        }
        if (minX == maxX || minY == maxY) {
            return false;
        }
        boolean c00 = false;
        boolean c01 = false;
        boolean c10 = false;
        boolean c11 = false;
        for (int i = 0; i < 4; i++) {
            boolean onLeft = px[i] == minX;
            boolean onRight = px[i] == maxX;
            boolean onTop = py[i] == minY;
            boolean onBottom = py[i] == maxY;
            if (!(onLeft || onRight) || !(onTop || onBottom)) {
                return false;
            }
            if (onLeft && onTop) c00 = true;
            if (onLeft && onBottom) c01 = true;
            if (onRight && onTop) c10 = true;
            if (onRight && onBottom) c11 = true;
        }
        if (!(c00 && c01 && c10 && c11)) {
            return false;
        }
        if (rect != null) {
            rect.set(minX, minY, maxX, maxY);
        }
        return true;
    }

    public void offset(float dx, float dy) {
        if (count == 0) {
            lastX += dx;
            lastY += dy;
            return;
        }
        for (int i = 0; i < count; i++) {
            px[i] += dx;
            py[i] += dy;
        }
        minX += dx;
        maxX += dx;
        minY += dy;
        maxY += dy;
        lastX += dx;
        lastY += dy;
    }

    public boolean op(Path path, Op op) {
        return false;
    }

    public boolean op(Path path1, Path path2, Op op) {
        return false;
    }

    public void setFillType(FillType fillType) {}

    public void transform(Matrix matrix) {
        if (matrix == null || count == 0) {
            return;
        }
        float[] v = new float[9];
        matrix.getValues(v);
        hasBounds = false;
        for (int i = 0; i < count; i++) {
            float x = v[0] * px[i] + v[1] * py[i] + v[2];
            float y = v[3] * px[i] + v[4] * py[i] + v[5];
            px[i] = x;
            py[i] = y;
            if (!hasBounds) {
                minX = x;
                maxX = x;
                minY = y;
                maxY = y;
                hasBounds = true;
            } else {
                if (x < minX) minX = x;
                if (x > maxX) maxX = x;
                if (y < minY) minY = y;
                if (y > maxY) maxY = y;
            }
        }
        float lx = v[0] * lastX + v[1] * lastY + v[2];
        float ly = v[3] * lastX + v[4] * lastY + v[5];
        lastX = lx;
        lastY = ly;
    }

    int pointCount() {
        return count;
    }

    float pointX(int index) {
        return px[index];
    }

    float pointY(int index) {
        return py[index];
    }

    boolean contourStart(int index) {
        return start[index];
    }

    boolean contourClosed(int index) {
        return closed[index];
    }

    public static class Direction {
        public static final Direction CW = new Direction();
        public static final Direction CCW = new Direction();

        public Direction() {}
    }

    public static class FillType {
        public static final FillType WINDING = new FillType();
        public static final FillType EVEN_ODD = new FillType();
        public static final FillType INVERSE_WINDING = new FillType();
        public static final FillType INVERSE_EVEN_ODD = new FillType();

        public FillType() {}
    }

    public static class Op {
        public static final Op DIFFERENCE = new Op();
        public static final Op INTERSECT = new Op();
        public static final Op UNION = new Op();
        public static final Op XOR = new Op();
        public static final Op REVERSE_DIFFERENCE = new Op();

        public Op() {}
    }
}
