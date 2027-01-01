package java.lang;

public class Character {
    public static native boolean isDigit(char ch);

    public static native boolean isLetter(char ch);

    public static native boolean isLetterOrDigit(char ch);

    public static native boolean isUpperCase(char ch);

    public static native boolean isLowerCase(char ch);

    public static native boolean isWhitespace(char ch);

    public static native boolean isSpaceChar(char ch);

    public static native boolean isAlphabetic(int codePoint);

    public static native int getNumericValue(char ch);

    public static native int digit(char ch, int radix);

    public static native char toUpperCase(char ch);

    public static native char toLowerCase(char ch);

    public static native String toString(char value);

    public static native Character valueOf(char value);

    public native char charValue();

    public static final class UnicodeBlock {
        public static UnicodeBlock of(int codePoint) { return null; }
    }
}
