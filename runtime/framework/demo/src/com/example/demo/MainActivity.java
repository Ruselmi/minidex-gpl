package com.example.demo;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

public class MainActivity extends Activity {
    private TextView label;
    private int clicks;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Log.i("Demo", "onCreate");
        LinearLayout root = new LinearLayout(this);
        label = new TextView(this);
        label.setId(1001);
        label.setText("Hello from minidex");
        root.addView(label);
        Button button = new Button(this);
        button.setId(1002);
        button.setText("Tap me");
        button.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                clicks++;
                label.setText("clicked " + clicks);
                Log.i("Demo", "clicked " + clicks);
            }
        });
        root.addView(button);
        setContentView(root);
        Toast.makeText(this, "launched", Toast.LENGTH_SHORT).show();
    }

    @Override
    public void onStart() {
        super.onStart();
        Log.i("Demo", "onStart");
    }

    @Override
    public void onResume() {
        super.onResume();
        Log.i("Demo", "onResume");
    }
}
