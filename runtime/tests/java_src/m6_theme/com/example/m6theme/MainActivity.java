package com.example.m6theme;

import android.app.Activity;
import android.content.res.Resources;
import android.content.res.TypedArray;
import android.os.Bundle;
import android.util.Log;
import android.util.TypedValue;

public class MainActivity extends Activity {
    static final int ATTR_COLOR_PRIMARY = 0x7f010000;
    static final int ATTR_TEXT_COLOR = 0x7f010001;
    static final int ATTR_TEXT_SIZE = 0x7f010002;
    static final int ATTR_IS_ENABLED = 0x7f010003;
    static final int ATTR_TITLE = 0x7f010004;
    static final int ATTR_DIVIDER = 0x7f010005;
    static final int ATTR_MISSING = 0x7f010006;

    static final int STYLE_THEME_BASE = 0x7f050000;
    static final int STYLE_THEME_APPCOMPAT = 0x7f050001;
    static final int STYLE_THEME_DERIVED = 0x7f050002;

    private String summary = "";
    private String derivedSummary = "";
    private TypedArray lastArray;

    public String summary() {
        return summary;
    }

    public TypedArray lastArray() {
        return lastArray;
    }

    public String derivedSummary() {
        return derivedSummary;
    }

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Resources res = getResources();
        Resources.Theme theme = res.newTheme();
        theme.applyStyle(STYLE_THEME_BASE, true);
        theme.applyStyle(STYLE_THEME_APPCOMPAT, true);

        TypedArray ta = theme.obtainStyledAttributes(new int[] {
                ATTR_COLOR_PRIMARY, ATTR_TEXT_COLOR, ATTR_TEXT_SIZE, ATTR_IS_ENABLED,
                ATTR_TITLE, ATTR_DIVIDER, ATTR_MISSING });
        lastArray = ta;
        int colorPrimary = ta.getColor(0, 0);
        int textColor = ta.getColor(1, 0);
        int textSize = ta.getDimensionPixelSize(2, 0);
        int textSizeFloat = (int) ta.getDimension(2, 0f);
        boolean enabled = ta.getBoolean(3, false);
        String title = ta.getString(4);
        int divider = ta.getColor(5, 0);
        int missing = ta.getColor(6, -1);
        boolean hasMissing = ta.hasValue(6);
        boolean missingValue = ta.getValue(6, new TypedValue());
        int missingType = ta.getType(6);
        int colorType = ta.getType(0);

        TypedValue tv = new TypedValue();
        theme.resolveAttribute(ATTR_COLOR_PRIMARY, tv, true);

        Resources.Theme derived = res.newTheme();
        derived.applyStyle(STYLE_THEME_DERIVED, false);
        TypedArray da = derived.obtainStyledAttributes(new int[] {
                ATTR_TEXT_COLOR, ATTR_TITLE, ATTR_IS_ENABLED });
        int derivedColor = da.getColor(0, 0);
        String derivedTitle = da.getString(1);
        boolean derivedEnabled = da.getBoolean(2, true);

        TypedArray oa = theme.obtainStyledAttributes(STYLE_THEME_BASE, new int[] { ATTR_TEXT_COLOR });
        int overrideColor = oa.getColor(0, 0);

        summary = "cp=" + hex(colorPrimary) + " tc=" + hex(textColor) + " size=" + textSize
                + " dim=" + textSizeFloat + " en=" + enabled + " title=" + title
                + " div=" + hex(divider) + " missing=" + missing + " has=" + hasMissing
                + " value=" + missingValue + " type=" + missingType + " attr=" + hex(tv.data)
                + " colorType=" + colorType;
        derivedSummary = hex(derivedColor) + "/" + derivedTitle + "/" + derivedEnabled
                + "/" + hex(overrideColor);
        Log.i("M6Theme", summary);
        Log.i("M6Theme", derivedSummary);
        ta.recycle();
    }

    private static String hex(int v) {
        String s = Integer.toHexString(v);
        while (s.length() < 8) {
            s = "0" + s;
        }
        return s;
    }
}
