package androidx.compose.material;

import android.content.Context;
import android.util.AttributeSet;

public class Button extends android.widget.Button {
    public Button(Context context) {
        super(context);
    }

    public Button(Context context, CharSequence text) {
        super(context);
        setText(text);
    }

    public Button(Context context, AttributeSet attrs) {
        super(context);
    }

    public Button(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context);
    }
}
