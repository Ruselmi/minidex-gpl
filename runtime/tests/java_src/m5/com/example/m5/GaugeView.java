package com.example.m5;

import android.content.Context;
import android.util.Log;
import android.view.View;

public class GaugeView extends View {
    public GaugeView(Context context) {
        super(context);
    }

    @Override
    public void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        setMeasuredDimension(60, 24);
        Log.i("M5", "gauge-onMeasure " + MeasureSpec.getMode(widthMeasureSpec) + ":"
                + MeasureSpec.getSize(widthMeasureSpec) + " "
                + MeasureSpec.getMode(heightMeasureSpec) + ":"
                + MeasureSpec.getSize(heightMeasureSpec));
    }

    @Override
    public void onLayout(boolean changed, int l, int t, int r, int b) {
        Log.i("M5", "gauge-onLayout " + l + "," + t + "," + r + "," + b
                + " " + getMeasuredWidth() + "x" + getMeasuredHeight());
    }
}
