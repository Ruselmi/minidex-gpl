package android.text;

public class Layout {
    public static final int DIR_LEFT_TO_RIGHT = 1;
    public static final int DIR_RIGHT_TO_LEFT = 0;

    public Layout() {}

    public int getLineCount() {
        return 0;
    }

    public int getHeight() {
        return 0;
    }

    public int getWidth() {
        return 0;
    }

    public int getLineTop(int line) {
        return 0;
    }

    public int getLineBaseline(int line) {
        return 0;
    }

    public float getPrimaryHorizontal(int offset) {
        return 0f;
    }

    public int getLineForVertical(int y) {
        return 0;
    }

    public int getOffsetForHorizontal(int line, float horiz) {
        return 0;
    }

    public CharSequence getText() {
        return "";
    }

    public void draw(android.graphics.Canvas p0) {}
    public static float getDesiredWidth(java.lang.CharSequence p0, android.text.TextPaint p1) { return 0.0f; }
    public int getEllipsisCount(int p0) { return 0; }
    public int getLineEnd(int p0) { return 0; }
    public float getLineWidth(int p0) { return 0.0f; }
    public android.text.TextPaint getPaint() { return null; }
    public static class Alignment {
    }
}
