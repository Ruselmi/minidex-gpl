import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferencesImpl;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Point;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Message;
import android.view.Display;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManagerImpl;
import android.widget.ImageView;
import android.widget.TextView;
import android.widget.Toast;

public class FrameworkExpand7 {
    static class Widget extends View {
        Widget(Context c) {
            super(c);
        }
    }

    public static void main(String[] args) {
        Context ctx = new Context();

        // Intent surface
        Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com/a?x=1"));
        intent.addCategory(Intent.CATEGORY_BROWSABLE);
        intent.addCategory(Intent.CATEGORY_DEFAULT);
        intent.putExtra("i", 7);
        intent.putExtra("b", true);
        intent.putExtra("l", 1234567890123L);
        intent.putExtra("s", "hello");
        intent.putExtra("f", 2.5f);
        intent.putExtra("d", 3.25);
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        intent.setPackage("com.example.pkg");
        System.out.println(intent.getAction());
        System.out.println(intent.getDataString());
        System.out.println(intent.getIntExtra("i", -1));
        System.out.println(intent.getBooleanExtra("b", false));
        System.out.println(intent.getLongExtra("l", 0L));
        System.out.println(intent.getStringExtra("s"));
        System.out.println(intent.getFloatExtra("f", 0f));
        System.out.println(intent.getDoubleExtra("d", 0.0));
        System.out.println(intent.hasExtra("missing"));
        System.out.println(intent.hasCategory(Intent.CATEGORY_BROWSABLE));
        System.out.println(intent.getCategories().size());
        System.out.println(intent.getFlags());
        System.out.println(intent.getPackage());
        System.out.println(intent.removeFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP).getFlags());
        Bundle extra = new Bundle();
        extra.putInt("k", 9);
        intent.putExtras(extra);
        System.out.println(intent.getExtras().getInt("k"));
        System.out.println(intent.cloneFilter().getAction());
        Intent plain = new Intent("com.example.ACT");
        plain.setClassName("com.example", "com.example.Main");
        System.out.println(plain.getComponent().flattenToString());
        System.out.println(Intent.normalizeMimeType("Text/Plain"));

        // Uri builder
        Uri built = Uri.parse("https://host").buildUpon()
                .appendPath("v1")
                .appendPath("items")
                .appendQueryParameter("q", "a b")
                .fragment("top")
                .build();
        System.out.println(built.toString());
        System.out.println(built.getPathSegments().size());
        System.out.println(built.getQueryParameter("q"));
        System.out.println(built.getFragment());
        System.out.println(Uri.encode("a b/c"));
        System.out.println(Uri.decode("a%20b+c"));

        // Drawable state
        Drawable d = new Drawable();
        d.setCallback(null);
        System.out.println(d.getCallback() == null);
        System.out.println(d.setState(new int[] {1, 2}));
        System.out.println(d.getState().length);
        System.out.println(d.setState(new int[] {1, 2}));
        System.out.println(d.isStateful());
        System.out.println(d.getLevel());
        System.out.println(d.getPadding(new android.graphics.Rect()));
        System.out.println(d.getAlpha());
        ColorDrawable cd = new ColorDrawable(0xff112233);
        System.out.println(cd.getColor());

        // ViewGroup children
        Widget host = new Widget(ctx);
        ViewGroup group = new ViewGroup(ctx);
        Widget a = new Widget(ctx);
        Widget b = new Widget(ctx);
        Widget c = new Widget(ctx);
        group.addView(a);
        group.addView(b);
        group.addView(c, 1);
        System.out.println(group.getChildCount());
        System.out.println(group.indexOfChild(b));
        System.out.println(group.indexOfChild(c));
        group.removeViewAt(1);
        System.out.println(group.getChildCount());
        group.removeAllViews();
        System.out.println(group.getChildCount());
        System.out.println(ViewGroup.getChildMeasureSpec(0x40000000 | 200, 20, -1));
        System.out.println(ViewGroup.getChildMeasureSpec(0x40000000 | 200, 20, 50));

        // ImageView scale type enum
        ImageView iv = new ImageView(ctx);
        iv.setScaleType(ImageView.ScaleType.CENTER_CROP);
        System.out.println(iv.getScaleType());
        iv.setScaleType(ImageView.ScaleType.FIT_XY);
        System.out.println(iv.getScaleType());
        Drawable image = new ColorDrawable(0xff000000);
        iv.setImageDrawable(image);
        System.out.println(iv.getDrawable() == image);

        // Handler callback ctor + removeMessages
        Handler h = new Handler(Looper.getMainLooper(), new Handler.Callback() {
            public boolean handleMessage(Message msg) {
                return msg.what == 3;
            }
        });
        System.out.println(h.getLooper() == Looper.getMainLooper());
        Message m = h.obtainMessage(3, 11, 22);
        System.out.println(m.what + ":" + m.arg1 + ":" + m.arg2);
        h.removeMessages(3);
        h.removeMessages(3, null);
        h.sendMessageAtFrontOfQueue(m);

        // Toast with CharSequence
        Toast toast = Toast.makeText(ctx, (CharSequence) "Hi", Toast.LENGTH_SHORT);
        System.out.println(toast != null);

        // Display
        Display display = new WindowManagerImpl().getDefaultDisplay();
        Point p = new Point();
        display.getSize(p);
        System.out.println(p.x + "x" + p.y);
        display.getRealSize(p);
        System.out.println(p.x + "x" + p.y);

        // SharedPreferences string set
        SharedPreferencesImpl sp = new SharedPreferencesImpl();
        java.util.HashSet<String> tags = new java.util.HashSet<String>();
        tags.add("one");
        tags.add("two");
        sp.edit().putStringSet("tags", tags).apply();
        System.out.println(sp.getStringSet("tags", null).size());
        System.out.println(sp.getStringSet("none", tags).size());

        // Paint metrics and filters
        Paint paint = new Paint();
        paint.setTextSize(10f);
        System.out.println(paint.ascent() + ":" + paint.descent());
        Paint.FontMetricsInt fm = paint.getFontMetricsInt();
        System.out.println(fm.ascent + ":" + fm.descent);
        ColorFilter cf = paint.setColorFilter((ColorFilter) null);
        System.out.println(cf == null);
        paint.setPathEffect(null);
        paint.setShader(null);

        // MotionEvent pointer lookup
        MotionEvent event = MotionEvent.obtain(0L, 10L, MotionEvent.ACTION_DOWN, 5.0f, 6.0f, 0);
        System.out.println(event.findPointerIndex(0));
        System.out.println(event.findPointerIndex(9));
        System.out.println(event.getHistorySize());

        System.out.println("done");
    }
}
