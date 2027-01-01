package com.example.statedemo;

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
    private int counter;
    private String note = "fresh";
    private boolean bumped;
    private long stamp;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        label = (TextView) findViewById(ID_LABEL);
        Button button = (Button) findViewById(ID_BUTTON);
        if (savedInstanceState != null) {
            counter = savedInstanceState.getInt("counter", 0);
            note = savedInstanceState.getString("note", "fresh");
            bumped = savedInstanceState.getBoolean("bumped", false);
            stamp = savedInstanceState.getLong("stamp", 0L);
            if (counter > 0) {
                label.setText("clicked " + counter);
            }
            Bundle meta = savedInstanceState.getBundle("meta");
            if (meta != null) {
                Log.i("StateDemo", "meta=" + meta.getString("tag") + ":"
                        + meta.getInt("level", 0));
            }
            Log.i("StateDemo", "restored counter=" + counter + " note=" + note
                    + " bumped=" + bumped + " stamp=" + stamp);
        } else {
            Log.i("StateDemo", "cold start");
        }
        button.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                counter++;
                bumped = true;
                stamp = 100L + counter;
                note = "clicked " + counter;
                label.setText(note);
                Log.i("StateDemo", "clicked " + counter);
            }
        });
    }

    @Override
    public void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        outState.putInt("counter", counter);
        outState.putString("note", note);
        outState.putBoolean("bumped", bumped);
        outState.putLong("stamp", stamp);
        Bundle meta = new Bundle();
        meta.putString("tag", "nested");
        meta.putInt("level", counter);
        outState.putBundle("meta", meta);
        Log.i("StateDemo", "saved counter=" + counter + " note=" + note);
    }

    @Override
    public void onDestroy() {
        super.onDestroy();
        Log.i("StateDemo", "onDestroy counter=" + counter);
    }
}
