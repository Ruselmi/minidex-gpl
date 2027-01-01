package android.widget;

import android.content.Context;
import android.util.Log;

public class Toast {
    public static final int LENGTH_SHORT = 0;
    public static final int LENGTH_LONG = 1;

    private String text = "";

    private Toast() {}

    public static Toast makeText(Context context, String text, int duration) {
        Toast t = new Toast();
        t.text = text;
        return t;
    }

    public static Toast makeText(Context context, CharSequence text, int duration) {
        Toast t = new Toast();
        t.text = text == null ? "" : text.toString();
        return t;
    }

    public void show() {
        Log.i("Toast", text);
    }

    public void setGravity(int gravity, int xOffset, int yOffset) {}
}
