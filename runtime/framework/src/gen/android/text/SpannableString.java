package android.text;

public class SpannableString extends Editable {
    public SpannableString(java.lang.CharSequence source) {
        super(source);
    }

    public SpannableString(java.lang.String source) {
        super(source);
    }

    public void setSpan(java.lang.Object what, int start, int end, int flags) {
        super.setSpan(what, start, end, flags);
    }

    public void removeSpan(java.lang.Object what) {
        super.removeSpan(what);
    }
}
