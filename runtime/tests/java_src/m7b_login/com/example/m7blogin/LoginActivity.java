package com.example.m7blogin;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.TextView;

public class LoginActivity extends Activity {
    private static final int LAYOUT_LOGIN = 0x7f020000;
    private static final int ID_EMAIL = 0x7f030002;
    private static final int ID_PASSWORD = 0x7f030003;
    private static final int ID_LOGIN = 0x7f030004;
    private static final int ID_STATUS = 0x7f030005;

    private EditText email;
    private EditText password;
    private TextView status;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_LOGIN);
        email = (EditText) findViewById(ID_EMAIL);
        password = (EditText) findViewById(ID_PASSWORD);
        status = (TextView) findViewById(ID_STATUS);

        ((Button) findViewById(ID_LOGIN)).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                submit();
            }
        });
        Log.i("Login", "ready");
    }

    private void submit() {
        String em = email.getText().trim();
        String pw = password.getText();
        if (em.length() == 0 || em.indexOf('@') <= 0) {
            status.setText("Invalid email");
            Log.i("Login", "invalid reason=email email=" + em);
            return;
        }
        if (pw.length() < 4) {
            status.setText("Password too short");
            Log.i("Login", "invalid reason=password email=" + em);
            return;
        }
        Intent intent = new Intent();
        intent.setClassName(this, "com.example.m7blogin.WelcomeActivity");
        intent.putExtra("email", em);
        intent.putExtra("remember", true);
        intent.putExtra("visits", 1);
        startActivity(intent);

        // The headless runtime has no activity stack, so deliver the same
        // Intent to the second activity in-process as well.
        WelcomeActivity next = new WelcomeActivity();
        next.setIntent(intent);
        next.onCreate(new Bundle());

        status.setText("Opening...");
        Log.i("Login", "ok email=" + em + " -> WelcomeActivity");
    }
}
