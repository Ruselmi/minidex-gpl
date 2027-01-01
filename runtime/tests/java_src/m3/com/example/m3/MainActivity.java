package com.example.m3;

import android.app.Activity;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.TextView;

import java.lang.reflect.Method;

public class MainActivity extends Activity {
    private static final int RES_STRING_GREETING = 0x7f010000;
    private static final int RES_STRING_HINT = 0x7f010001;
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_LABEL = 0x7f030001;
    private static final int ID_BUTTON = 0x7f030002;
    private static final int ID_INPUT = 0x7f030003;

    interface Formatter {
        String format(int n, String s);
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

        String greeting = getResources().getString(RES_STRING_GREETING);
        input.setHint(getResources().getString(RES_STRING_HINT));
        input.setText("seed");

        Bundle bundle = new Bundle();
        bundle.putInt("clicks", 4);
        clicks = bundle.getInt("clicks", -1);

        String reflected;
        try {
            Class<?> cls = Class.forName("com.example.m3.MainActivity");
            Method m = cls.getMethod("statusLine", int.class, String.class);
            reflected = (String) m.invoke(this, new Object[] { Integer.valueOf(2), greeting });
        } catch (Exception e) {
            reflected = "reflect-error";
        }

        Formatter formatter = (n, s) -> n + ":" + s;
        String lam = formatter.format(3, "ok");

        final String[] posted = new String[1];
        Handler handler = new Handler(Looper.getMainLooper());
        handler.post(() -> { posted[0] = "posted"; });

        final int[] worker = new int[1];
        Thread thread = new Thread(() -> { worker[0] = 41; });
        thread.start();
        try {
            thread.join();
        } catch (InterruptedException e) {
            worker[0] = -1;
        }

        int caught = 0;
        try {
            throw new IllegalStateException("boom");
        } catch (IllegalStateException e) {
            caught = 1;
        }

        String initial = String.format(
                "%s clicks=%d refl=%s lambda=%s post=%s thread=%d catch=%d",
                greeting, clicks, reflected, lam, posted[0], worker[0] + 1, caught);
        label.setText(initial);
        Log.i("M3", initial);

        button.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                clicks++;
                String msg = String.format(
                        "click %d input=%s hint=%s", clicks, input.getText(), input.getHint());
                label.setText(msg);
                Log.i("M3", msg);
            }
        });
    }
}
