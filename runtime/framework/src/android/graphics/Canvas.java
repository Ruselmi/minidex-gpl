package android.graphics;

public class Canvas {
    private static final int MAX_SAVE = 64;

    private Bitmap bitmap;
    private int width;
    private int height;

    private float scaleX = 1f;
    private float scaleY = 1f;
    private float transX = 0f;
    private float transY = 0f;
    private int clipLeft = 0;
    private int clipTop = 0;
    private int clipRight = 0;
    private int clipBottom = 0;

    private int saveCount;
    private final float[] saveSx = new float[MAX_SAVE];
    private final float[] saveSy = new float[MAX_SAVE];
    private final float[] saveTx = new float[MAX_SAVE];
    private final float[] saveTy = new float[MAX_SAVE];
    private final int[] saveClipL = new int[MAX_SAVE];
    private final int[] saveClipT = new int[MAX_SAVE];
    private final int[] saveClipR = new int[MAX_SAVE];
    private final int[] saveClipB = new int[MAX_SAVE];

    private static final String[] FONT = new String[] {
        ".###.#...##..###.#.###..##...#.###.",
        "..#...##....#....#....#....#...###.",
        ".###.#...#....#...#...#...#...#####",
        "####.....#....#.###.....#....#####.",
        "...#...##..#.#.#..#.#####...#....#.",
        "######....####.....#....##...#.###.",
        ".###.#....#....####.#...##...#.###.",
        "#####....#...#...#...#....#....#...",
        ".###.#...##...#.###.#...##...#.###.",
        ".###.#...##...#.####....#....#.###.",
        ".###.#...##...#######...##...##...#",
        "####.#...##...#####.#...##...#####.",
        ".###.#...##....#....#....#...#.###.",
        "###..#..#.#...##...##...##..#.###..",
        "######....#....####.#....#....#####",
        "######....#....####.#....#....#....",
        ".###.#...##....#.####...##...#.###.",
        "#...##...##...#######...##...##...#",
        ".###...#....#....#....#....#...###.",
        "..###...#....#....#....#.#..#..##..",
        "#...##..#.#.#..##...#.#..#..#.#...#",
        "#....#....#....#....#....#....#####",
        "#...###.###.#.##.#.##...##...##...#",
        "#...###..##.#.##..###...##...##...#",
        ".###.#...##...##...##...##...#.###.",
        "####.#...##...#####.#....#....#....",
        ".###.#...##...##...##.#.##..#..##.#",
        "####.#...##...#####.#.#..#..#.#...#",
        ".#####....#.....###.....#....#####.",
        "#####..#....#....#....#....#....#..",
        "#...##...##...##...##...##...#.###.",
        "#...##...##...##...##...#.#.#...#..",
        "#...##...##...##.#.##.#.###.###...#",
        "#...##...#.#.#...#...#.#.#...##...#",
        "#...##...#.#.#...#....#....#....#..",
        "#####....#...#...#...#...#....#####",
    };

    public Canvas() {}

    public Canvas(Bitmap bitmap) {
        setBitmap(bitmap);
    }

    public void setBitmap(Bitmap bitmap) {
        this.bitmap = bitmap;
        if (bitmap != null) {
            this.width = bitmap.getWidth();
            this.height = bitmap.getHeight();
        } else {
            this.width = 0;
            this.height = 0;
        }
        this.scaleX = 1f;
        this.scaleY = 1f;
        this.transX = 0f;
        this.transY = 0f;
        this.clipLeft = 0;
        this.clipTop = 0;
        this.clipRight = this.width;
        this.clipBottom = this.height;
        this.saveCount = 0;
    }

    public Bitmap getBitmap() {
        return bitmap;
    }

    public int getWidth() {
        return width;
    }

    public int getHeight() {
        return height;
    }

    public int save() {
        if (saveCount < MAX_SAVE) {
            saveSx[saveCount] = scaleX;
            saveSy[saveCount] = scaleY;
            saveTx[saveCount] = transX;
            saveTy[saveCount] = transY;
            saveClipL[saveCount] = clipLeft;
            saveClipT[saveCount] = clipTop;
            saveClipR[saveCount] = clipRight;
            saveClipB[saveCount] = clipBottom;
            saveCount++;
        }
        return saveCount;
    }

    public int saveLayer(RectF bounds, Paint paint) {
        return save();
    }

    public int saveLayer(float left, float top, float right, float bottom, Paint paint) {
        return save();
    }

    public void restore() {
        if (saveCount > 0) {
            saveCount--;
            scaleX = saveSx[saveCount];
            scaleY = saveSy[saveCount];
            transX = saveTx[saveCount];
            transY = saveTy[saveCount];
            clipLeft = saveClipL[saveCount];
            clipTop = saveClipT[saveCount];
            clipRight = saveClipR[saveCount];
            clipBottom = saveClipB[saveCount];
        }
    }

    public void restoreToCount(int saveCount) {
        int target = saveCount < 0 ? 0 : saveCount;
        while (this.saveCount > target) {
            restore();
        }
    }

    public int getSaveCount() {
        return saveCount;
    }

    public void translate(float dx, float dy) {
        transX += dx * scaleX;
        transY += dy * scaleY;
    }

    public void scale(float sx, float sy) {
        scaleX *= sx;
        scaleY *= sy;
    }

    public void scale(float sx, float sy, float px, float py) {
        translate(px, py);
        scale(sx, sy);
        translate(-px, -py);
    }

    public void rotate(float degrees) {}

    public void rotate(float degrees, float px, float py) {}

    public void skew(float sx, float sy) {}

    public boolean clipRect(RectF rect) {
        if (rect == null) {
            return false;
        }
        return clipRect(rect.left, rect.top, rect.right, rect.bottom);
    }

    public boolean clipRect(Rect rect) {
        if (rect == null) {
            return false;
        }
        return clipRect(rect.left, rect.top, rect.right, rect.bottom);
    }

    public boolean clipRect(float left, float top, float right, float bottom) {
        float dx0 = transX + left * scaleX;
        float dx1 = transX + right * scaleX;
        if (dx0 > dx1) {
            float t = dx0;
            dx0 = dx1;
            dx1 = t;
        }
        float dy0 = transY + top * scaleY;
        float dy1 = transY + bottom * scaleY;
        if (dy0 > dy1) {
            float t = dy0;
            dy0 = dy1;
            dy1 = t;
        }
        int nl = (int) Math.floor(dx0);
        int nt = (int) Math.floor(dy0);
        int nr = (int) Math.ceil(dx1);
        int nb = (int) Math.ceil(dy1);
        if (nl > clipLeft) clipLeft = nl;
        if (nt > clipTop) clipTop = nt;
        if (nr < clipRight) clipRight = nr;
        if (nb < clipBottom) clipBottom = nb;
        return clipLeft < clipRight && clipTop < clipBottom;
    }

    public boolean clipRect(int left, int top, int right, int bottom) {
        return clipRect((float) left, (float) top, (float) right, (float) bottom);
    }

    public void drawColor(int color) {
        if (bitmap == null) {
            return;
        }
        for (int y = clipTop; y < clipBottom; y++) {
            for (int x = clipLeft; x < clipRight; x++) {
                blendPixel(x, y, color, 255);
            }
        }
    }

    public void drawRGB(int r, int g, int b) {
        drawColor(Color.rgb(r, g, b));
    }

    public void drawARGB(int a, int r, int g, int b) {
        drawColor(Color.argb(a, r, g, b));
    }

    public void drawPaint(Paint paint) {
        drawColor(paint == null ? 0xFF000000 : paint.getColor());
    }

    public void drawPoint(float x, float y, Paint paint) {
        drawRect(x, y, x + 1f, y + 1f, paint);
    }

    public void drawLine(float startX, float startY, float stopX, float stopY, Paint paint) {
        if (bitmap == null || scaleX == 0f || scaleY == 0f) {
            return;
        }
        int color = paintColor(paint);
        int alpha = paintAlpha(paint);
        float x0 = transX + startX * scaleX;
        float y0 = transY + startY * scaleY;
        float x1 = transX + stopX * scaleX;
        float y1 = transY + stopY * scaleY;
        float hw = strokeHalf(paint);
        float minX = x0 < x1 ? x0 : x1;
        float maxX = x0 < x1 ? x1 : x0;
        float minY = y0 < y1 ? y0 : y1;
        float maxY = y0 < y1 ? y1 : y0;
        int bx0 = (int) Math.floor(minX - hw - 1f);
        int bx1 = (int) Math.ceil(maxX + hw + 1f);
        int by0 = (int) Math.floor(minY - hw - 1f);
        int by1 = (int) Math.ceil(maxY + hw + 1f);
        if (bx0 < clipLeft) bx0 = clipLeft;
        if (by0 < clipTop) by0 = clipTop;
        if (bx1 > clipRight) bx1 = clipRight;
        if (by1 > clipBottom) by1 = clipBottom;
        float dx = x1 - x0;
        float dy = y1 - y0;
        float len2 = dx * dx + dy * dy;
        float r2 = hw * hw;
        for (int y = by0; y < by1; y++) {
            float py = (float) y;
            for (int x = bx0; x < bx1; x++) {
                float px = (float) x;
                float t = 0f;
                if (len2 > 0f) {
                    t = ((px - x0) * dx + (py - y0) * dy) / len2;
                    if (t < 0f) t = 0f;
                    if (t > 1f) t = 1f;
                }
                float qx = x0 + t * dx - px;
                float qy = y0 + t * dy - py;
                if (qx * qx + qy * qy <= r2) {
                    blendPixel(x, y, color, alpha);
                }
            }
        }
    }

    public void drawLines(float[] pts, Paint paint) {
        if (pts == null) {
            return;
        }
        for (int i = 0; i + 3 < pts.length; i += 4) {
            drawLine(pts[i], pts[i + 1], pts[i + 2], pts[i + 3], paint);
        }
    }

    public void drawLines(float[] p0, int p1, int p2, android.graphics.Paint p3) {
        if (p0 == null) {
            return;
        }
        for (int i = p1; i + 3 < p2 && i + 3 < p0.length; i += 4) {
            drawLine(p0[i], p0[i + 1], p0[i + 2], p0[i + 3], p3);
        }
    }

    public void drawRect(float left, float top, float right, float bottom, Paint paint) {
        if (bitmap == null || scaleX == 0f || scaleY == 0f) {
            return;
        }
        if (left > right) {
            float t = left;
            left = right;
            right = t;
        }
        if (top > bottom) {
            float t = top;
            top = bottom;
            bottom = t;
        }
        if (right <= left || bottom <= top) {
            return;
        }
        int color = paintColor(paint);
        int alpha = paintAlpha(paint);
        int style = paintStyle(paint);
        if (style != 1) {
            fillRectLocal(left, top, right, bottom, color, alpha);
        }
        if (style != 0) {
            float hw = strokeHalf(paint);
            rectStrokeLocal(left, top, right, bottom, hw, color, alpha);
        }
    }

    public void drawRect(RectF rect, Paint paint) {
        if (rect != null) {
            drawRect(rect.left, rect.top, rect.right, rect.bottom, paint);
        }
    }

    public void drawRect(Rect rect, Paint paint) {
        if (rect != null) {
            drawRect((float) rect.left, (float) rect.top, (float) rect.right, (float) rect.bottom, paint);
        }
    }

    public void drawRoundRect(RectF rect, float rx, float ry, Paint paint) {
        if (rect != null) {
            drawRoundRect(rect.left, rect.top, rect.right, rect.bottom, rx, ry, paint);
        }
    }

    public void drawRoundRect(float left, float top, float right, float bottom, float rx, float ry, Paint paint) {
        if (bitmap == null || scaleX == 0f || scaleY == 0f) {
            return;
        }
        if (left > right) {
            float t = left;
            left = right;
            right = t;
        }
        if (top > bottom) {
            float t = top;
            top = bottom;
            bottom = t;
        }
        if (right <= left || bottom <= top) {
            return;
        }
        if (rx < 0f) rx = 0f;
        if (ry < 0f) ry = 0f;
        if (rx > (right - left) * 0.5f) rx = (right - left) * 0.5f;
        if (ry > (bottom - top) * 0.5f) ry = (bottom - top) * 0.5f;
        int color = paintColor(paint);
        int alpha = paintAlpha(paint);
        int style = paintStyle(paint);
        float hw = strokeHalf(paint);
        float pad = style == 0 ? 0f : hw;
        float dx0 = transX + (left - pad) * scaleX;
        float dx1 = transX + (right + pad) * scaleX;
        if (dx0 > dx1) {
            float t = dx0;
            dx0 = dx1;
            dx1 = t;
        }
        float dy0 = transY + (top - pad) * scaleY;
        float dy1 = transY + (bottom + pad) * scaleY;
        if (dy0 > dy1) {
            float t = dy0;
            dy0 = dy1;
            dy1 = t;
        }
        int bx0 = (int) Math.floor(dx0);
        int bx1 = (int) Math.ceil(dx1);
        int by0 = (int) Math.floor(dy0);
        int by1 = (int) Math.ceil(dy1);
        if (bx0 < clipLeft) bx0 = clipLeft;
        if (by0 < clipTop) by0 = clipTop;
        if (bx1 > clipRight) bx1 = clipRight;
        if (by1 > clipBottom) by1 = clipBottom;
        for (int y = by0; y < by1; y++) {
            float ly = (y + 0.5f - transY) / scaleY;
            for (int x = bx0; x < bx1; x++) {
                float lx = (x + 0.5f - transX) / scaleX;
                boolean hit = false;
                if (style != 1 && insideRoundRect(lx, ly, left, top, right, bottom, rx, ry)) {
                    hit = true;
                }
                if (!hit && style != 0) {
                    boolean outer = insideRoundRect(lx, ly, left - hw, top - hw, right + hw, bottom + hw,
                            rx + hw, ry + hw);
                    boolean inner = insideRoundRect(lx, ly, left + hw, top + hw, right - hw, bottom - hw,
                            rx - hw, ry - hw);
                    if (outer && !inner) {
                        hit = true;
                    }
                }
                if (hit) {
                    blendPixel(x, y, color, alpha);
                }
            }
        }
    }

    public void drawCircle(float cx, float cy, float radius, Paint paint) {
        if (bitmap == null || scaleX == 0f || scaleY == 0f || radius <= 0f) {
            return;
        }
        int color = paintColor(paint);
        int alpha = paintAlpha(paint);
        int style = paintStyle(paint);
        float hw = strokeHalf(paint);
        float rOuter = radius + hw;
        float rInner = radius - hw;
        float maxS = Math.max(Math.abs(scaleX), Math.abs(scaleY));
        float dcx = transX + cx * scaleX;
        float dcy = transY + cy * scaleY;
        float reach = rOuter * maxS + 1f;
        int bx0 = (int) Math.floor(dcx - reach);
        int bx1 = (int) Math.ceil(dcx + reach);
        int by0 = (int) Math.floor(dcy - reach);
        int by1 = (int) Math.ceil(dcy + reach);
        if (bx0 < clipLeft) bx0 = clipLeft;
        if (by0 < clipTop) by0 = clipTop;
        if (bx1 > clipRight) bx1 = clipRight;
        if (by1 > clipBottom) by1 = clipBottom;
        float r2 = radius * radius;
        float ro2 = rOuter * rOuter;
        float ri2 = rInner * rInner;
        for (int y = by0; y < by1; y++) {
            float ly = (y + 0.5f - transY) / scaleY;
            float dy = ly - cy;
            for (int x = bx0; x < bx1; x++) {
                float lx = (x + 0.5f - transX) / scaleX;
                float dx = lx - cx;
                float d2 = dx * dx + dy * dy;
                boolean hit;
                if (style == 0) {
                    hit = d2 <= r2;
                } else if (style == 1) {
                    hit = d2 <= ro2 && (rInner <= 0f || d2 > ri2);
                } else {
                    hit = d2 <= r2 || (d2 <= ro2 && (rInner <= 0f || d2 > ri2));
                }
                if (hit) {
                    blendPixel(x, y, color, alpha);
                }
            }
        }
    }

    public void drawOval(RectF oval, Paint paint) {
        if (oval != null) {
            drawOval(oval.left, oval.top, oval.right, oval.bottom, paint);
        }
    }

    public void drawOval(float left, float top, float right, float bottom, Paint paint) {
        if (bitmap == null || scaleX == 0f || scaleY == 0f) {
            return;
        }
        if (left > right) {
            float t = left;
            left = right;
            right = t;
        }
        if (top > bottom) {
            float t = top;
            top = bottom;
            bottom = t;
        }
        float rx = (right - left) * 0.5f;
        float ry = (bottom - top) * 0.5f;
        if (rx <= 0f || ry <= 0f) {
            return;
        }
        float cx = (left + right) * 0.5f;
        float cy = (top + bottom) * 0.5f;
        int color = paintColor(paint);
        int alpha = paintAlpha(paint);
        int style = paintStyle(paint);
        float hw = strokeHalf(paint);
        float maxS = Math.max(Math.abs(scaleX), Math.abs(scaleY));
        float dcx = transX + cx * scaleX;
        float dcy = transY + cy * scaleY;
        float reach = Math.max(rx, ry) * maxS + hw * maxS + 1f;
        int bx0 = (int) Math.floor(dcx - reach);
        int bx1 = (int) Math.ceil(dcx + reach);
        int by0 = (int) Math.floor(dcy - reach);
        int by1 = (int) Math.ceil(dcy + reach);
        if (bx0 < clipLeft) bx0 = clipLeft;
        if (by0 < clipTop) by0 = clipTop;
        if (bx1 > clipRight) bx1 = clipRight;
        if (by1 > clipBottom) by1 = clipBottom;
        float irx = rx - hw;
        float iry = ry - hw;
        float orx = rx + hw;
        float ory = ry + hw;
        for (int y = by0; y < by1; y++) {
            float ly = (y + 0.5f - transY) / scaleY;
            float dy = ly - cy;
            for (int x = bx0; x < bx1; x++) {
                float lx = (x + 0.5f - transX) / scaleX;
                float dx = lx - cx;
                boolean hit = false;
                if (style != 1 && inEllipse(dx, dy, rx, ry)) {
                    hit = true;
                }
                if (!hit && style != 0) {
                    boolean outer = inEllipse(dx, dy, orx, ory);
                    boolean inner = inEllipse(dx, dy, irx, iry);
                    hit = outer && !inner;
                }
                if (hit) {
                    blendPixel(x, y, color, alpha);
                }
            }
        }
    }

    public void drawArc(RectF oval, float startAngle, float sweepAngle, boolean useCenter, Paint paint) {
        if (oval != null) {
            drawOval(oval.left, oval.top, oval.right, oval.bottom, paint);
        }
    }

    public void drawPath(Path path, Paint paint) {}

    public void drawText(String text, float x, float y, Paint paint) {
        if (text == null || text.length() == 0) {
            return;
        }
        drawText(text, 0, text.length(), x, y, paint);
    }

    public void drawText(String text, int start, int end, float x, float y, Paint paint) {
        if (text == null) {
            return;
        }
        if (start < 0) start = 0;
        if (end > text.length()) end = text.length();
        if (end <= start) {
            return;
        }
        float textSize = paint == null ? 12f : paint.getTextSize();
        if (textSize <= 0f) {
            return;
        }
        float scale = textSize / 7f;
        float advance = 6f * scale;
        int len = end - start;
        float total = len * advance - scale;
        Paint.Align align = paint == null ? Paint.Align.LEFT : paint.getTextAlign();
        float originX = x;
        if (align == Paint.Align.CENTER) {
            originX = x - total * 0.5f;
        } else if (align == Paint.Align.RIGHT) {
            originX = x - total;
        }
        float originY = y - 7f * scale;
        int color = paintColor(paint);
        int alpha = paintAlpha(paint);
        for (int i = start; i < end; i++) {
            char c = text.charAt(i);
            float gx = originX + (i - start) * advance;
            int idx = glyphIndex(c);
            String glyph = idx >= 0 ? FONT[idx] : null;
            for (int row = 0; row < 7; row++) {
                float gy = originY + row * scale;
                for (int col = 0; col < 5; col++) {
                    boolean on;
                    if (c == ' ') {
                        on = false;
                    } else if (glyph == null) {
                        on = true;
                    } else {
                        on = glyph.charAt(row * 5 + col) == '#';
                    }
                    if (on) {
                        float px = gx + col * scale;
                        fillRectLocal(px, gy, px + scale, gy + scale, color, alpha);
                    }
                }
            }
        }
    }

    public void drawText(char[] text, int index, int count, float x, float y, Paint paint) {
        if (text == null) {
            return;
        }
        if (index < 0) index = 0;
        if (count < 0) count = 0;
        if (index + count > text.length) count = text.length - index;
        char[] copy = new char[count];
        for (int i = 0; i < count; i++) {
            copy[i] = text[index + i];
        }
        drawText(new String(copy), 0, count, x, y, paint);
    }

    public void drawText(CharSequence text, int start, int end, float x, float y, Paint paint) {
        if (text == null) {
            return;
        }
        drawText(text.toString(), start, end, x, y, paint);
    }

    public void drawBitmap(Bitmap bitmap, float left, float top, Paint paint) {}

    public void drawBitmap(Bitmap bitmap, Rect src, Rect dest, Paint paint) {}

    public void drawBitmap(Bitmap bitmap, Rect src, RectF dest, Paint paint) {}

    public boolean clipOutRect(android.graphics.RectF p0) { return false; }
    public boolean clipPath(android.graphics.Path p0) { return false; }
    public boolean clipPath(android.graphics.Path p0, android.graphics.Region.Op p1) { return false; }
    public boolean clipRect(android.graphics.Rect p0, android.graphics.Region.Op p1) { return false; }
    public boolean clipRect(android.graphics.RectF p0, android.graphics.Region.Op p1) { return false; }
    public void concat(android.graphics.Matrix p0) {}
    public void drawBitmap(android.graphics.Bitmap p0, android.graphics.Matrix p1, android.graphics.Paint p2) {}
    public boolean getClipBounds(android.graphics.Rect p0) { return false; }
    public void getMatrix(android.graphics.Matrix p0) {}
    public int saveLayerAlpha(float p0, float p1, float p2, float p3, int p4) { return 0; }

    private static int paintColor(Paint paint) {
        return paint == null ? 0xFF000000 : paint.getColor();
    }

    private static int paintAlpha(Paint paint) {
        int a = paint == null ? 255 : paint.getAlpha();
        if (a < 0) a = 0;
        if (a > 255) a = 255;
        return a;
    }

    private static int paintStyle(Paint paint) {
        if (paint == null) {
            return 0;
        }
        Paint.Style s = paint.getStyle();
        if (s == Paint.Style.STROKE) {
            return 1;
        }
        if (s == Paint.Style.FILL_AND_STROKE) {
            return 2;
        }
        return 0;
    }

    private static float strokeHalf(Paint paint) {
        float w = paint == null ? 0f : paint.getStrokeWidth();
        if (w < 1f) {
            w = 1f;
        }
        return w * 0.5f;
    }

    private static int glyphIndex(char c) {
        if (c >= '0' && c <= '9') {
            return c - '0';
        }
        if (c >= 'A' && c <= 'Z') {
            return 10 + (c - 'A');
        }
        if (c >= 'a' && c <= 'z') {
            return 10 + (c - 'a');
        }
        return -1;
    }

    private static boolean inEllipse(float dx, float dy, float rx, float ry) {
        if (rx <= 0f || ry <= 0f) {
            return false;
        }
        float nx = dx / rx;
        float ny = dy / ry;
        return nx * nx + ny * ny <= 1f;
    }

    private void blendPixel(int x, int y, int color, int alpha) {
        if (x < clipLeft || y < clipTop || x >= clipRight || y >= clipBottom) {
            return;
        }
        int dst = bitmap.getPixel(x, y);
        int srcAlpha = ((color >>> 24) & 0xFF) * alpha / 255;
        if (srcAlpha <= 0) {
            return;
        }
        int out;
        if (srcAlpha >= 255) {
            out = color | 0xFF000000;
        } else {
            int dstAlpha = (dst >>> 24) & 0xFF;
            int sr = (color >> 16) & 0xFF;
            int sg = (color >> 8) & 0xFF;
            int sb = color & 0xFF;
            int dr = (dst >> 16) & 0xFF;
            int dg = (dst >> 8) & 0xFF;
            int db = dst & 0xFF;
            int inv = 255 - srcAlpha;
            int dstPart = dstAlpha * inv / 255;
            int outAlpha = srcAlpha + dstPart;
            if (outAlpha <= 0) {
                out = 0;
            } else {
                int or = (sr * srcAlpha + dr * dstPart) / outAlpha;
                int og = (sg * srcAlpha + dg * dstPart) / outAlpha;
                int ob = (sb * srcAlpha + db * dstPart) / outAlpha;
                out = (outAlpha << 24) | (or << 16) | (og << 8) | ob;
            }
        }
        bitmap.setPixel(x, y, out);
    }

    private void fillRectLocal(float left, float top, float right, float bottom, int color, int alpha) {
        if (bitmap == null || scaleX == 0f || scaleY == 0f) {
            return;
        }
        if (right <= left || bottom <= top) {
            return;
        }
        float dx0 = transX + left * scaleX;
        float dx1 = transX + right * scaleX;
        if (dx0 > dx1) {
            float t = dx0;
            dx0 = dx1;
            dx1 = t;
        }
        float dy0 = transY + top * scaleY;
        float dy1 = transY + bottom * scaleY;
        if (dy0 > dy1) {
            float t = dy0;
            dy0 = dy1;
            dy1 = t;
        }
        int x0 = (int) Math.floor(dx0);
        int x1 = (int) Math.ceil(dx1);
        int y0 = (int) Math.floor(dy0);
        int y1 = (int) Math.ceil(dy1);
        if (x0 < clipLeft) x0 = clipLeft;
        if (y0 < clipTop) y0 = clipTop;
        if (x1 > clipRight) x1 = clipRight;
        if (y1 > clipBottom) y1 = clipBottom;
        for (int y = y0; y < y1; y++) {
            float ly = (y + 0.5f - transY) / scaleY;
            if (ly < top || ly >= bottom) {
                continue;
            }
            for (int x = x0; x < x1; x++) {
                float lx = (x + 0.5f - transX) / scaleX;
                if (lx < left || lx >= right) {
                    continue;
                }
                blendPixel(x, y, color, alpha);
            }
        }
    }

    private void rectStrokeLocal(float left, float top, float right, float bottom, float hw,
            int color, int alpha) {
        if (bitmap == null || scaleX == 0f || scaleY == 0f) {
            return;
        }
        float dx0 = transX + (left - hw) * scaleX;
        float dx1 = transX + (right + hw) * scaleX;
        if (dx0 > dx1) {
            float t = dx0;
            dx0 = dx1;
            dx1 = t;
        }
        float dy0 = transY + (top - hw) * scaleY;
        float dy1 = transY + (bottom + hw) * scaleY;
        if (dy0 > dy1) {
            float t = dy0;
            dy0 = dy1;
            dy1 = t;
        }
        int x0 = (int) Math.floor(dx0);
        int x1 = (int) Math.ceil(dx1);
        int y0 = (int) Math.floor(dy0);
        int y1 = (int) Math.ceil(dy1);
        if (x0 < clipLeft) x0 = clipLeft;
        if (y0 < clipTop) y0 = clipTop;
        if (x1 > clipRight) x1 = clipRight;
        if (y1 > clipBottom) y1 = clipBottom;
        float il = left + hw;
        float it = top + hw;
        float ir = right - hw;
        float ib = bottom - hw;
        boolean hasInner = ir > il && ib > it;
        for (int y = y0; y < y1; y++) {
            float ly = (y + 0.5f - transY) / scaleY;
            if (ly < top - hw || ly >= bottom + hw) {
                continue;
            }
            for (int x = x0; x < x1; x++) {
                float lx = (x + 0.5f - transX) / scaleX;
                if (lx < left - hw || lx >= right + hw) {
                    continue;
                }
                if (hasInner && lx >= il && lx < ir && ly >= it && ly < ib) {
                    continue;
                }
                blendPixel(x, y, color, alpha);
            }
        }
    }

    private static boolean insideRoundRect(float lx, float ly, float left, float top, float right,
            float bottom, float rx, float ry) {
        if (lx < left || ly < top || lx >= right || ly >= bottom) {
            return false;
        }
        if (rx <= 0f || ry <= 0f) {
            return true;
        }
        float cx = lx;
        float cy = ly;
        if (lx < left + rx) {
            cx = left + rx;
        } else if (lx > right - rx) {
            cx = right - rx;
        }
        if (ly < top + ry) {
            cy = top + ry;
        } else if (ly > bottom - ry) {
            cy = bottom - ry;
        }
        if (cx == lx || cy == ly) {
            return true;
        }
        float dx = (lx - cx) / rx;
        float dy = (ly - cy) / ry;
        return dx * dx + dy * dy <= 1f;
    }
}
