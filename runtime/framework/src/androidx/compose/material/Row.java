package androidx.compose.material;

import android.content.Context;
import android.util.AttributeSet;

public class Row extends android.widget.LinearLayout {
    public Row(Context context) {
        super(context);
        setOrientation(HORIZONTAL);
    }

    public Row(Context context, AttributeSet attrs) {
        super(context);
        setOrientation(HORIZONTAL);
    }
}
