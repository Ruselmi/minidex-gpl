package android.text;

public interface InputFilter {
    CharSequence filter(CharSequence source, int start, int end, Spanned dest, int dstart, int dend);

    interface LengthFilter extends InputFilter {
        int getMax();
    }
}
