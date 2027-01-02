package android.text;

public class SpannableStringBuilder implements Spannable, CharSequence {
    private final Editable editable;

    public SpannableStringBuilder() {
        this.editable = new Editable();
    }

    public SpannableStringBuilder(java.lang.CharSequence p0) {
        this.editable = new Editable(p0);
    }

    public SpannableStringBuilder(java.lang.CharSequence p0, int p1, int p2) {
        if (p0 == null || p1 < 0 || p2 < p1 || p2 > p0.length()) {
            this.editable = new Editable();
        } else {
            this.editable = new Editable(p0.subSequence(p1, p2));
        }
    }

    public android.text.SpannableStringBuilder append(char p0) {
        editable.append(p0);
        return this;
    }

    public android.text.SpannableStringBuilder append(java.lang.CharSequence p0) {
        editable.append(p0);
        return this;
    }

    public android.text.SpannableStringBuilder append(java.lang.CharSequence p0, int p1, int p2) {
        editable.append(p0, p1, p2);
        return this;
    }

    public android.text.SpannableStringBuilder append(
            java.lang.CharSequence p0, java.lang.Object p1, int p2) {
        int start = editable.length();
        editable.append(p0);
        if (p1 != null) {
            editable.setSpan(p1, start, editable.length(), p2);
        }
        return this;
    }

    public android.text.SpannableStringBuilder delete(int p0, int p1) {
        editable.delete(p0, p1);
        return this;
    }

    public android.text.SpannableStringBuilder insert(int p0, java.lang.CharSequence p1) {
        editable.insert(p0, p1);
        return this;
    }

    public android.text.SpannableStringBuilder insert(
            int p0, java.lang.CharSequence p1, int p2, int p3) {
        if (p1 != null && p2 >= 0 && p3 >= p2 && p3 <= p1.length()) {
            editable.insert(p0, p1.subSequence(p2, p3));
        }
        return this;
    }

    public android.text.SpannableStringBuilder replace(int p0, int p1, java.lang.CharSequence p2) {
        editable.replace(p0, p1, p2);
        return this;
    }

    public android.text.SpannableStringBuilder replace(
            int p0, int p1, java.lang.CharSequence p2, int p3, int p4) {
        if (p2 != null && p3 >= 0 && p4 >= p3 && p4 <= p2.length()) {
            editable.replace(p0, p1, p2.subSequence(p3, p4));
        }
        return this;
    }

    public int length() {
        return editable.length();
    }

    public char charAt(int index) {
        return editable.charAt(index);
    }

    public java.lang.CharSequence subSequence(int start, int end) {
        return editable.subSequence(start, end);
    }

    public int getSpanEnd(java.lang.Object p0) {
        return editable.getSpanEnd(p0);
    }

    public int getSpanFlags(java.lang.Object p0) {
        return editable.getSpanFlags(p0);
    }

    public int getSpanStart(java.lang.Object p0) {
        return editable.getSpanStart(p0);
    }

    public java.lang.Object[] getSpans(int p0, int p1, java.lang.Class p2) {
        return editable.getSpans(p0, p1, p2);
    }

    public int nextSpanTransition(int p0, int p1, java.lang.Class p2) {
        return editable.nextSpanTransition(p0, p1, p2);
    }

    public void removeSpan(java.lang.Object p0) {
        editable.removeSpan(p0);
    }

    public void setSpan(java.lang.Object p0, int p1, int p2, int p3) {
        editable.setSpan(p0, p1, p2, p3);
    }

    public java.lang.String toString() {
        return editable.toString();
    }
}
