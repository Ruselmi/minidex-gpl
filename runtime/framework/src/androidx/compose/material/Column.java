package androidx.compose.material;

import android.content.Context;
import android.util.AttributeSet;

public class Column extends android.widget.LinearLayout {
    public Column(Context context) {
        super(context);
        setOrientation(VERTICAL);
    }

    public Column(Context context, AttributeSet attrs) {
        super(context);
        setOrientation(VERTICAL);
    }
}
