package com.example.resarray;

import android.app.Activity;
import android.content.res.Resources;
import android.os.Bundle;
import android.util.Log;

public class MainActivity extends Activity {
    static final int STRING_ARRAY = 0x7f020000;
    static final int INT_ARRAY = 0x7f020001;
    static final int COLOR_PRIMARY = 0x7f030000;
    static final int DIMEN_SPACING = 0x7f040000;
    static final int DIMEN_HALF = 0x7f040003;

    public String summary;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Resources res = getResources();
        String[] words = res.getStringArray(STRING_ARRAY);
        int[] nums = res.getIntArray(INT_ARRAY);
        int color = res.getColor(COLOR_PRIMARY);
        int spacing = (int) res.getDimension(DIMEN_SPACING);
        int spacingPx = res.getDimensionPixelSize(DIMEN_SPACING);
        int halfPx = res.getDimensionPixelSize(DIMEN_HALF);
        summary = "words=" + words.length + ":" + words[0] + ":" + words[2]
                + " nums=" + nums.length + ":" + nums[0] + ":" + nums[4]
                + " color=" + Integer.toHexString(color)
                + " spacing=" + spacing
                + " px=" + spacingPx + " half=" + halfPx;
        Log.i("ResArray", summary);
    }
}
