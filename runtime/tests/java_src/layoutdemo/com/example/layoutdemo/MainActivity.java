package com.example.layoutdemo;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_LABEL = 0x7f030001;
    private static final int ID_BUTTON = 0x7f030002;

    private TextView label;
    private int clicks;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        label = (TextView) findViewById(ID_LABEL);
        Button button = (Button) findViewById(ID_BUTTON);
        button.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                clicks++;
                label.setText("clicked " + clicks);
                Log.i("LayoutDemo", "clicked " + clicks);
            }
        });
    }
}
