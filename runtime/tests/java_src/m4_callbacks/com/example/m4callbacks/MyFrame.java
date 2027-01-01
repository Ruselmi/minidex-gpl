package com.example.m4callbacks;

import android.content.Context;
import android.util.Log;
import android.view.View;
import android.widget.FrameLayout;

public class MyFrame extends FrameLayout {
    public static final String TAG = "M4C";

    public MyFrame(Context context) {
        super(context);
    }

    @Override
    public void onLayout(boolean changed, int l, int t, int r, int b) {
        int x = 12;
        int count = getChildCount();
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            int w = child.getMeasuredWidth();
            int h = child.getMeasuredHeight();
            child.layout(x, 20, x + w, 20 + h);
            x += w + 4;
        }
        Log.i(TAG, "frame-onLayout " + l + "," + t + "," + r + "," + b + " count=" + count);
    }
}
