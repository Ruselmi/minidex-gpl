package com.example.m4callbacks;

import android.content.Context;
import android.util.Log;
import android.view.View;

public class MyBox extends View {
    public static final String TAG = "M4C";

    public MyBox(Context context) {
        super(context);
    }

    @Override
    public void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        Log.i(TAG, "box-onMeasure " + mode(widthMeasureSpec) + ":"
                + MeasureSpec.getSize(widthMeasureSpec) + " " + mode(heightMeasureSpec) + ":"
                + MeasureSpec.getSize(heightMeasureSpec));
        setMeasuredDimension(40, 30);
    }

    @Override
    public void onLayout(boolean changed, int l, int t, int r, int b) {
        Log.i(TAG, "box-onLayout " + l + "," + t + "," + r + "," + b
                + " " + getMeasuredWidth() + "x" + getMeasuredHeight());
    }

    static String mode(int spec) {
        int m = MeasureSpec.getMode(spec);
        if (m == MeasureSpec.EXACTLY) {
            return "EXACTLY";
        }
        if (m == MeasureSpec.AT_MOST) {
            return "AT_MOST";
        }
        return "UNSPECIFIED";
    }
}
