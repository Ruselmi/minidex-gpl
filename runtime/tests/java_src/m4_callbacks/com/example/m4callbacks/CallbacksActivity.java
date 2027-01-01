package com.example.m4callbacks;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;

public class CallbacksActivity extends Activity {
    public MyFrame frame;
    public MyBox box;
    public TextView label;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        frame = new MyFrame(this);
        frame.setId(0x7f010000);
        box = new MyBox(this);
        box.setId(0x7f010001);
        frame.addView(box);
        label = new TextView(this);
        label.setId(0x7f010002);
        label.setText("Hi");
        frame.addView(label);
        setContentView(frame);
    }
}
