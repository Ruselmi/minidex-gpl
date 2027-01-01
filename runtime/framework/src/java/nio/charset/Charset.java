package java.nio.charset;

public abstract class Charset {
    private final String name;

    protected Charset(String canonicalName, String[] aliases) {
        this.name = canonicalName;
    }

    public static Charset forName(String charsetName) {
        if ("UTF-8".equalsIgnoreCase(charsetName) || "utf8".equalsIgnoreCase(charsetName)) {
            return StandardCharsets.UTF_8;
        }
        if ("ISO-8859-1".equalsIgnoreCase(charsetName)) {
            return StandardCharsets.ISO_8859_1;
        }
        if ("US-ASCII".equalsIgnoreCase(charsetName)) {
            return StandardCharsets.US_ASCII;
        }
        if ("UTF-16".equalsIgnoreCase(charsetName)) {
            return StandardCharsets.UTF_16;
        }
        throw new IllegalArgumentException("Unsupported charset: " + charsetName);
    }

    public static boolean isSupported(String charsetName) {
        try {
            forName(charsetName);
            return true;
        } catch (RuntimeException e) {
            return false;
        }
    }

    public final String name() {
        return name;
    }

    public String displayName() {
        return name;
    }

    public String toString() {
        return name;
    }

    public boolean equals(Object o) {
        return (o instanceof Charset) && ((Charset) o).name.equals(name);
    }

    public int hashCode() {
        return name.hashCode();
    }

    public static java.nio.charset.Charset defaultCharset() { return null; }
}
