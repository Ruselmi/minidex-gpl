package com.example.intentdemo;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_LABEL = 0x7f030001;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        TextView label = (TextView) findViewById(ID_LABEL);
        Intent intent = getIntent();
        String name = intent == null ? null : intent.getStringExtra("name");
        String text = name == null ? "no name" : "Hello, " + name;
        label.setText(text);
        Log.i("IntentDemo", "name=" + name);
    }
}
