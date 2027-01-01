package android.text;

public class TextPaint extends android.graphics.Paint {
    public int bgColor;
    public int baselineShift;
    public int linkColor;
    public int[] drawableState;
    public int flags;

    public TextPaint() {
        super();
    }

    public TextPaint(int flags) {
        super(flags);
    }

    public TextPaint(android.graphics.Paint p) {
        super(p);
    }

    public java.lang.String getFontVariationSettings() { return null; }
    public android.os.LocaleList getTextLocales() { return null; }
    public void set(android.text.TextPaint p0) {}
}
