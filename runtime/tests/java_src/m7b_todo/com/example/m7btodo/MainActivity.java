package com.example.m7btodo;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_TASK1 = 0x7f030002;
    private static final int ID_TASK2 = 0x7f030003;
    private static final int ID_TASK3 = 0x7f030004;
    private static final int ID_COUNTER = 0x7f030005;
    private static final int ID_RESET = 0x7f030006;
    private static final int ID_ALL = 0x7f030007;

    private CheckBox[] tasks;
    private TextView counter;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        counter = (TextView) findViewById(ID_COUNTER);
        tasks = new CheckBox[] {
            (CheckBox) findViewById(ID_TASK1),
            (CheckBox) findViewById(ID_TASK2),
            (CheckBox) findViewById(ID_TASK3),
        };
        wire(0, "task1");
        wire(1, "task2");
        wire(2, "task3");

        ((Button) findViewById(ID_RESET)).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                for (int i = 0; i < tasks.length; i++) {
                    tasks[i].setChecked(false);
                }
                update("reset");
            }
        });
        ((Button) findViewById(ID_ALL)).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                for (int i = 0; i < tasks.length; i++) {
                    tasks[i].setChecked(true);
                }
                update("all");
            }
        });
        update("init");
    }

    private void wire(final int index, final String name) {
        tasks[index].setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                tasks[index].toggle();
                update("toggle " + name + " checked=" + tasks[index].isChecked());
            }
        });
    }

    private void update(String action) {
        int done = 0;
        for (int i = 0; i < tasks.length; i++) {
            if (tasks[i].isChecked()) {
                done++;
            }
        }
        String text = done + "/3 done";
        counter.setText(text);
        Log.i("Todo", action + " " + text);
    }
}
