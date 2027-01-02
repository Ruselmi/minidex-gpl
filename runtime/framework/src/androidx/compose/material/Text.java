package androidx.compose.material;

import android.content.Context;
import android.util.AttributeSet;

public class Text extends android.widget.TextView {
    public Text(Context context) {
        super(context);
    }

    public Text(Context context, CharSequence text) {
        super(context);
        setText(text);
    }

    public Text(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public Text(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }
}
