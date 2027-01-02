package com.example.m7blogin;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

public class WelcomeActivity extends Activity {
    private static final int LAYOUT_WELCOME = 0x7f020001;
    private static final int ID_WELCOME = 0x7f030007;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_WELCOME);
        TextView welcome = (TextView) findViewById(ID_WELCOME);
        Intent intent = getIntent();
        String email = intent == null ? "" : intent.getStringExtra("email");
        boolean remember = intent != null && intent.getBooleanExtra("remember", false);
        int visits = intent == null ? 0 : intent.getIntExtra("visits", 0);
        if (welcome != null) {
            welcome.setText("Welcome, " + email);
        }
        Log.i("Welcome", "email=" + email + " remember=" + remember + " visits=" + visits);
    }
}
