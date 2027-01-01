package com.example.m5;

import android.animation.ValueAnimator;
import android.app.Activity;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.lang.reflect.Method;

public class MainActivity extends Activity {
    private static final int RES_STRING_GREETING = 0x7f010000;
    private static final int RES_STRING_HINT = 0x7f010001;
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_ROOT = 0x7f030000;
    private static final int ID_LABEL = 0x7f030001;
    private static final int ID_BUTTON = 0x7f030002;
    private static final int ID_INPUT = 0x7f030003;
    private static final int ID_GAUGE = 0x7f030004;
    private static final int RES_ARRAY_WORDS = 0x7f040000;
    private static final int RES_COLOR_ACCENT = 0x7f050000;
    private static final int RES_DIMEN_GAP = 0x7f060000;

    interface Joiner {
        String join(String a, int n);
    }

    private TextView label;
    private Button button;
    private EditText input;
    private int clicks;

    public String statusLine(int n, String s) {
        return n + "/" + s;
    }

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        label = (TextView) findViewById(ID_LABEL);
        button = (Button) findViewById(ID_BUTTON);
        input = (EditText) findViewById(ID_INPUT);

        String greeting = getString(RES_STRING_GREETING);
        String hint = getResources().getString(RES_STRING_HINT);
        input.setHint(hint);
        input.setText("seed");

        String[] words = getResources().getStringArray(RES_ARRAY_WORDS);
        int accent = getColor(RES_COLOR_ACCENT);
        float gap = getResources().getDimension(RES_DIMEN_GAP);
        int gapPx = getResources().getDimensionPixelSize(RES_DIMEN_GAP);

        Bitmap bmp = Bitmap.createBitmap(16, 12, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(bmp);
        canvas.drawColor(0xFF000000);
        Paint paint = new Paint();
        paint.setColor(accent);
        canvas.drawRect(0f, 0f, 8f, 12f, paint);
        int[] px = new int[16 * 12];
        bmp.getPixels(px, 0, 16, 0, 0, 16, 12);
        int checksum = 0;
        for (int i = 0; i < px.length; i++) {
            int p = px[i];
            checksum += (p & 0xff) + ((p >> 8) & 0xff) + ((p >> 16) & 0xff);
        }

        final int[] anim = new int[1];
        ValueAnimator animator = ValueAnimator.ofInt(0, 10);
        animator.setDuration(50);
        animator.addUpdateListener(a -> {
            anim[0] = (int) (a.getAnimatedFraction() * 10.0f);
        });
        animator.start();

        final String[] posted = new String[1];
        Handler handler = new Handler(Looper.getMainLooper());
        handler.post(() -> {
            posted[0] = "posted";
        });

        String reflected;
        try {
            Class<?> cls = Class.forName("com.example.m5.MainActivity");
            Method m = cls.getMethod("statusLine", int.class, String.class);
            reflected = (String) m.invoke(this, new Object[] { Integer.valueOf(7), greeting });
        } catch (Exception e) {
            reflected = "reflect-error";
        }

        Joiner joiner = (a, n) -> a + ":" + n;
        String lam = joiner.join("lam", 3);

        LinearLayout root = (LinearLayout) findViewById(ID_ROOT);
        GaugeView gauge = new GaugeView(this);
        gauge.setId(ID_GAUGE);
        root.addView(gauge);

        String initial = String.format(
                "res=%s words=%d:%s color=%s gap=%d/%d anim=%d post=%s refl=%s lam=%s bmp=%dx%d cs=%d px=%s",
                greeting, words.length, words[0], Integer.toHexString(accent), (int) gap, gapPx,
                anim[0], posted[0], reflected, lam, bmp.getWidth(), bmp.getHeight(), checksum,
                Integer.toHexString(px[0]));
        label.setText(initial);
        Log.i("M5", initial);

        button.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                clicks++;
                String msg = String.format(
                        "click %d input=%s hint=%s anim=%d", clicks, input.getText(), input.getHint(), anim[0]);
                label.setText(msg);
                Log.i("M5", msg);
            }
        });
    }
}
