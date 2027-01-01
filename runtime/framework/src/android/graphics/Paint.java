package android.graphics;

public class Paint {
    public static final int ANTI_ALIAS_FLAG = 0x01;
    public static final int FILTER_BITMAP_FLAG = 0x02;
    public static final int DITHER_FLAG = 0x04;
    public static final int UNDERLINE_TEXT_FLAG = 0x08;
    public static final int STRIKE_THRU_TEXT_FLAG = 0x10;
    public static final int FAKE_BOLD_TEXT_FLAG = 0x20;
    public static final int LINEAR_TEXT_FLAG = 0x40;
    public static final int SUBPIXEL_TEXT_FLAG = 0x80;
    public static final int EMBEDDED_BITMAP_TEXT_FLAG = 0x100;

    public enum Style {
        FILL,
        STROKE,
        FILL_AND_STROKE
    }

    public enum Align {
        LEFT,
        CENTER,
        RIGHT
    }

    public enum Cap {
        BUTT,
        ROUND,
        SQUARE
    }

    public enum Join {
        MITER,
        ROUND,
        BEVEL
    }

    private int color = 0xFF000000;
    private float textSize = 12.0f;
    private boolean antiAlias;
    private boolean underline;
    private boolean strikeThru;
    private boolean fakeBold;
    private float strokeWidth;
    private float strokeMiter;
    private float textScaleX = 1.0f;
    private float textSkewX;
    private Style style = Style.FILL;
    private Align align = Align.LEFT;
    private Cap cap = Cap.BUTT;
    private Join join = Join.MITER;
    private Typeface typeface;
    private int alpha = 255;
    private int flags;
    private ColorFilter colorFilter;
    private PathEffect pathEffect;
    private Shader shader;
    private Xfermode xfermode;
    private float letterSpacing = 1.0f;

    public static class FontMetrics {
        public float top;
        public float ascent;
        public float descent;
        public float bottom;
        public float leading;
    }

    public static class FontMetricsInt {
        public int top;
        public int ascent;
        public int descent;
        public int bottom;
        public int leading;
    }

    public ColorFilter setColorFilter(ColorFilter colorFilter) {
        this.colorFilter = colorFilter;
        return colorFilter;
    }

    public ColorFilter setColorFilter(int color, PorterDuff.Mode mode) {
        this.colorFilter = new ColorFilter();
        return this.colorFilter;
    }

    public ColorFilter getColorFilter() {
        return colorFilter;
    }

    public PathEffect setPathEffect(PathEffect effect) {
        this.pathEffect = effect;
        return effect;
    }

    public PathEffect getPathEffect() {
        return pathEffect;
    }

    public Shader setShader(Shader shader) {
        this.shader = shader;
        return shader;
    }

    public Shader getShader() {
        return shader;
    }

    public Xfermode setXfermode(Xfermode xfermode) {
        this.xfermode = xfermode;
        return xfermode;
    }

    public Xfermode getXfermode() {
        return xfermode;
    }

    public float ascent() {
        return -textSize * 0.8f;
    }

    public float descent() {
        return textSize * 0.2f;
    }

    public float getFontMetrics(FontMetrics metrics) {
        if (metrics == null) {
            return textSize;
        }
        metrics.top = -textSize;
        metrics.ascent = -textSize * 0.8f;
        metrics.descent = textSize * 0.2f;
        metrics.bottom = textSize * 0.25f;
        metrics.leading = 0f;
        return textSize * 1.05f;
    }

    public float getFontMetrics(FontMetrics metrics, float scale) {
        return getFontMetrics(metrics) * scale;
    }

    public FontMetrics getFontMetrics() {
        FontMetrics m = new FontMetrics();
        getFontMetrics(m);
        return m;
    }

    public int getFontMetricsInt(FontMetricsInt metrics) {
        if (metrics == null) {
            return (int) textSize;
        }
        metrics.top = (int) (-textSize);
        metrics.ascent = (int) (-textSize * 0.8f);
        metrics.descent = (int) (textSize * 0.2f);
        metrics.bottom = (int) (textSize * 0.25f);
        metrics.leading = 0;
        return (int) (textSize * 1.05f);
    }

    public FontMetricsInt getFontMetricsInt() {
        FontMetricsInt m = new FontMetricsInt();
        getFontMetricsInt(m);
        return m;
    }

    public float getFontSpacing() {
        return textSize * 1.05f;
    }

    public void setLetterSpacing(float letterSpacing) {
        this.letterSpacing = letterSpacing;
    }

    public float getLetterSpacing() {
        return letterSpacing;
    }

    public void setSubpixelText(boolean subpixelText) {}

    public boolean isSubpixelText() {
        return false;
    }

    public void setLinearText(boolean linearText) {}

    public void setShadowLayer(float radius, float dx, float dy, int shadowColor) {}

    public void clearShadowLayer() {}

    public void setHinting(int mode) {}

    public float getTextRunAdvances(String text, int start, int end, int contextStart, int contextEnd,
            boolean isRtl, float[] advances, int advancesIndex) {
        return measureText(text, start, end);
    }

    public Paint() {}

    public Paint(int flags) {
        this.flags = flags;
        this.antiAlias = (flags & ANTI_ALIAS_FLAG) != 0;
    }

    public Paint(Paint paint) {
        if (paint != null) {
            this.color = paint.color;
            this.textSize = paint.textSize;
            this.antiAlias = paint.antiAlias;
            this.underline = paint.underline;
            this.strikeThru = paint.strikeThru;
            this.fakeBold = paint.fakeBold;
            this.strokeWidth = paint.strokeWidth;
            this.strokeMiter = paint.strokeMiter;
            this.textScaleX = paint.textScaleX;
            this.textSkewX = paint.textSkewX;
            this.style = paint.style;
            this.align = paint.align;
            this.cap = paint.cap;
            this.join = paint.join;
            this.typeface = paint.typeface;
            this.alpha = paint.alpha;
            this.flags = paint.flags;
        }
    }

    public void set(Paint src) {
        if (src != null) {
            this.color = src.color;
            this.textSize = src.textSize;
            this.antiAlias = src.antiAlias;
            this.underline = src.underline;
            this.strikeThru = src.strikeThru;
            this.fakeBold = src.fakeBold;
            this.strokeWidth = src.strokeWidth;
            this.strokeMiter = src.strokeMiter;
            this.textScaleX = src.textScaleX;
            this.textSkewX = src.textSkewX;
            this.style = src.style;
            this.align = src.align;
            this.cap = src.cap;
            this.join = src.join;
            this.typeface = src.typeface;
            this.alpha = src.alpha;
            this.flags = src.flags;
        }
    }

    public void reset() {
        color = 0xFF000000;
        textSize = 12.0f;
        antiAlias = false;
        underline = false;
        strikeThru = false;
        fakeBold = false;
        strokeWidth = 0f;
        strokeMiter = 4f;
        textScaleX = 1f;
        textSkewX = 0f;
        style = Style.FILL;
        align = Align.LEFT;
        cap = Cap.BUTT;
        join = Join.MITER;
        typeface = null;
        alpha = 255;
    }

    public int getColor() {
        return color;
    }

    public void setColor(int color) {
        this.color = color;
    }

    public int getAlpha() {
        return alpha;
    }

    public void setAlpha(int alpha) {
        this.alpha = alpha;
    }

    public int getFlags() {
        return flags;
    }

    public void setFlags(int flags) {
        this.flags = flags;
        this.antiAlias = (flags & ANTI_ALIAS_FLAG) != 0;
    }

    public float getTextSize() {
        return textSize;
    }

    public void setTextSize(float textSize) {
        this.textSize = textSize;
    }

    public float getTextScaleX() {
        return textScaleX;
    }

    public void setTextScaleX(float scaleX) {
        this.textScaleX = scaleX;
    }

    public boolean isAntiAlias() {
        return antiAlias;
    }

    public void setAntiAlias(boolean antiAlias) {
        this.antiAlias = antiAlias;
        if (antiAlias) {
            flags |= ANTI_ALIAS_FLAG;
        } else {
            flags &= ~ANTI_ALIAS_FLAG;
        }
    }

    public boolean isUnderlineText() {
        return underline;
    }

    public void setUnderlineText(boolean underlineText) {
        this.underline = underlineText;
    }

    public boolean isStrikeThruText() {
        return strikeThru;
    }

    public void setStrikeThruText(boolean strikeThruText) {
        this.strikeThru = strikeThruText;
    }

    public boolean isFakeBoldText() {
        return fakeBold;
    }

    public void setFakeBoldText(boolean fakeBoldText) {
        this.fakeBold = fakeBoldText;
    }

    public float getStrokeWidth() {
        return strokeWidth;
    }

    public void setStrokeWidth(float width) {
        this.strokeWidth = width;
    }

    public float getStrokeMiter() {
        return strokeMiter;
    }

    public void setStrokeMiter(float miter) {
        this.strokeMiter = miter;
    }

    public float getTextSkewX() {
        return textSkewX;
    }

    public void setTextSkewX(float skewX) {
        this.textSkewX = skewX;
    }

    public Style getStyle() {
        return style;
    }

    public void setStyle(Style style) {
        if (style != null) {
            this.style = style;
        }
    }

    public Align getTextAlign() {
        return align;
    }

    public void setTextAlign(Align align) {
        if (align != null) {
            this.align = align;
        }
    }

    public Cap getStrokeCap() {
        return cap;
    }

    public void setStrokeCap(Cap cap) {
        if (cap != null) {
            this.cap = cap;
        }
    }

    public Join getStrokeJoin() {
        return join;
    }

    public void setStrokeJoin(Join join) {
        if (join != null) {
            this.join = join;
        }
    }

    public Typeface getTypeface() {
        return typeface;
    }

    public Typeface setTypeface(Typeface typeface) {
        this.typeface = typeface;
        return typeface;
    }

    public float measureText(String text) {
        if (text == null) {
            return 0f;
        }
        return text.length() * textSize;
    }

    public float measureText(String text, int start, int end) {
        if (text == null || start < 0 || end > text.length() || end < start) {
            return 0f;
        }
        return (end - start) * textSize;
    }

    public float measureText(CharSequence text, int start, int end) {
        if (text == null || start < 0 || end > text.length() || end < start) {
            return 0f;
        }
        return (end - start) * textSize;
    }

    public void getTextBounds(String text, int start, int end, Rect bounds) {
        if (bounds != null) {
            int len = text == null ? 0 : end - start;
            if (len < 0) {
                len = 0;
            }
            bounds.set(0, 0, (int) (len * textSize), (int) textSize);
        }
    }

    public java.lang.String getFontFeatureSettings() { return null; }
    public java.util.Locale getTextLocale() { return null; }
    public boolean hasGlyph(java.lang.String p0) { return false; }
    public boolean isElegantTextHeight() { return false; }
    public void setFilterBitmap(boolean p0) {}
}
