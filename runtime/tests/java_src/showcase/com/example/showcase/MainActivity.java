package com.example.showcase;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.TextView;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashMap;

public class MainActivity extends Activity {
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_LABEL = 0x7f030001;
    private static final int ID_BUTTON = 0x7f030002;

    private TextView label;
    private int clicks;
    private long total;

    private static String tagForMode(int mode) {
        switch (mode) {
            case 1:
                return "solo";
            case 2:
                return "duo";
            case 3:
                return "triple";
            default:
                return "other";
        }
    }

    private String stateJson(int count, long value) {
        ArrayList<String> tags = new ArrayList<String>();
        tags.add("alpha");
        tags.add("beta");
        tags.add("gamma");
        HashMap<String, Integer> weights = new HashMap<String, Integer>();
        weights.put("alpha", 3);
        weights.put("beta", 5);
        weights.put("gamma", 8);
        JSONObject state = new JSONObject();
        try {
            state.put("count", count);
            state.put("total", value);
            state.put("tags", tags.size());
            state.put("weight", weights.get("beta"));
            state.put("clazz", getClass().getName());
        } catch (JSONException e) {
            return "{}";
        }
        return state.toString();
    }

    private static long scaleTotal(int count) {
        long base = 10000000000L + (long) count * 3L;
        return base / 4L;
    }

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        label = (TextView) findViewById(ID_LABEL);
        Button button = (Button) findViewById(ID_BUTTON);

        int start = 0;
        if (savedInstanceState != null) {
            start = savedInstanceState.getInt("clicks", 0);
            savedInstanceState.putInt("clicks", start + 1);
            start = savedInstanceState.getInt("clicks", 0) - 1;
        }
        clicks = start;

        int mode = Math.max(Math.abs(-3), start + 1);
        String tag = tagForMode(mode);
        total = scaleTotal(clicks) + 5L;

        String json = stateJson(clicks, total);
        String initial = String.format(
                "ready clicks=%d tag=%s total=%d %s", clicks, tag, total, json);
        label.setText(initial);
        Log.i("Showcase", initial);

        button.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                clicks++;
                total += 3L;
                String json = stateJson(clicks, total);
                String msg = String.format(
                        "click %d total=%d %s", clicks, total, json);
                label.setText(msg);
                Log.i("Showcase", msg);
            }
        });
    }
}
