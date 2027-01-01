package android.text;

public interface Spanned extends CharSequence {
    int SPAN_EXCLUSIVE_EXCLUSIVE = 33;
    int SPAN_EXCLUSIVE_INCLUSIVE = 34;
    int SPAN_INCLUSIVE_EXCLUSIVE = 17;
    int SPAN_INCLUSIVE_INCLUSIVE = 18;

    default int getSpanEnd(java.lang.Object p0) { return 0; }
    default int getSpanFlags(java.lang.Object p0) { return 0; }
    default int getSpanStart(java.lang.Object p0) { return 0; }
    default java.lang.Object[] getSpans(int p0, int p1, java.lang.Class p2) { return null; }
    default int nextSpanTransition(int p0, int p1, java.lang.Class p2) { return 0; }
}
