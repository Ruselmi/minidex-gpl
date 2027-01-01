package android.graphics;

public class Typeface {
    public static final int NORMAL = 0;
    public static final int BOLD = 1;
    public static final int ITALIC = 2;
    public static final int BOLD_ITALIC = 3;

    public static final Typeface DEFAULT = new Typeface("default", NORMAL);
    public static final Typeface DEFAULT_BOLD = new Typeface("default", BOLD);
    public static final Typeface SANS_SERIF = new Typeface("sans-serif", NORMAL);
    public static final Typeface SERIF = new Typeface("serif", NORMAL);
    public static final Typeface MONOSPACE = new Typeface("monospace", NORMAL);

    private final String family;
    private final int style;

    private Typeface(String family, int style) {
        this.family = family;
        this.style = style;
    }

    public static Typeface create(String familyName, int style) {
        return new Typeface(familyName == null ? "default" : familyName, style);
    }

    public static Typeface create(Typeface family, int style) {
        if (family == null) {
            return create("default", style);
        }
        return new Typeface(family.family, style);
    }

    public static Typeface defaultFromStyle(int style) {
        return new Typeface("default", style);
    }

    public int getStyle() {
        return style;
    }

    public String getFamily() {
        return family;
    }

    public final boolean isBold() {
        return (style & BOLD) != 0;
    }

    public final boolean isItalic() {
        return (style & ITALIC) != 0;
    }

    public static android.graphics.Typeface create(android.graphics.Typeface p0, int p1, boolean p2) { return null; }
    public static android.graphics.Typeface createFromFile(java.io.File p0) { return null; }
    public static android.graphics.Typeface createFromFile(java.lang.String p0) { return null; }
    public boolean equals(java.lang.Object p0) { return false; }
    public int getWeight() { return 0; }
    public static class Builder {
        public Builder(java.io.FileDescriptor p0) {}
        public android.graphics.Typeface build() { return null; }
        public android.graphics.Typeface.Builder setItalic(boolean p0) { return null; }
        public android.graphics.Typeface.Builder setWeight(int p0) { return null; }
    }
    public static class CustomFallbackBuilder {
        public CustomFallbackBuilder(android.graphics.fonts.FontFamily p0) {}
        public android.graphics.Typeface build() { return null; }
        public android.graphics.Typeface.CustomFallbackBuilder setStyle(android.graphics.fonts.FontStyle p0) { return null; }
    }
}
