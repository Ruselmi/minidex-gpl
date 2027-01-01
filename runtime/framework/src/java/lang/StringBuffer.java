package java.lang;

public final class StringBuffer implements CharSequence, Appendable, java.io.Serializable {
    private final StringBuilder sb = new StringBuilder();

    public StringBuffer() {
    }

    public StringBuffer(int capacity) {
    }

    public StringBuffer(String str) {
        sb.append(str);
    }

    public StringBuffer(CharSequence seq) {
        sb.append(seq);
    }

    public int length() {
        return sb.length();
    }

    public char charAt(int index) {
        return sb.charAt(index);
    }

    public CharSequence subSequence(int start, int end) {
        return sb.substring(start, end);
    }

    public StringBuffer append(String str) {
        sb.append(str);
        return this;
    }

    public StringBuffer append(Object obj) {
        sb.append(obj);
        return this;
    }

    public StringBuffer append(char c) {
        sb.append(c);
        return this;
    }

    public StringBuffer append(int i) {
        sb.append(i);
        return this;
    }

    public StringBuffer append(long l) {
        sb.append(l);
        return this;
    }

    public StringBuffer append(float f) {
        sb.append(f);
        return this;
    }

    public StringBuffer append(double d) {
        sb.append(d);
        return this;
    }

    public StringBuffer append(boolean b) {
        sb.append(b);
        return this;
    }

    public StringBuffer append(char[] str) {
        sb.append(str);
        return this;
    }

    public StringBuffer append(CharSequence csq) {
        sb.append(csq);
        return this;
    }

    public StringBuffer append(CharSequence csq, int start, int end) {
        sb.append(csq, start, end);
        return this;
    }

    public StringBuffer append(StringBuffer other) {
        sb.append(other == null ? "null" : other.toString());
        return this;
    }

    public StringBuffer insert(int index, String str) {
        sb.insert(index, str);
        return this;
    }

    public StringBuffer delete(int start, int end) {
        sb.delete(start, end);
        return this;
    }

    public StringBuffer deleteCharAt(int index) {
        sb.deleteCharAt(index);
        return this;
    }

    public void setLength(int newLength) {
        sb.setLength(newLength);
    }

    public StringBuffer reverse() {
        sb.reverse();
        return this;
    }

    public char[] getChars() {
        return sb.toString().toCharArray();
    }

    public String toString() {
        return sb.toString();
    }
}
