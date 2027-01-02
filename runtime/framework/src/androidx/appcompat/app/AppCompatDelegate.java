package androidx.appcompat.app;

import android.app.Activity;
import android.content.Context;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;

public class AppCompatDelegate {
    public static final int MODE_NIGHT_AUTO = 0;
    public static final int MODE_NIGHT_AUTO_TIME = 0;
    public static final int MODE_NIGHT_NO = 1;
    public static final int MODE_NIGHT_YES = 2;
    public static final int MODE_NIGHT_AUTO_DISPLAY = 3;
    public static final int MODE_NIGHT_FOLLOW_SYSTEM = -1;

    private static int defaultNightMode = MODE_NIGHT_FOLLOW_SYSTEM;

    private final Activity activity;
    private final ActionBar actionBar = new ActionBar();
    private int localNightMode = MODE_NIGHT_FOLLOW_SYSTEM;

    protected AppCompatDelegate(Activity activity) {
        this.activity = activity;
    }

    public static AppCompatDelegate create(Activity activity) {
        return new AppCompatDelegate(activity);
    }

    public static void setDefaultNightMode(int mode) {
        defaultNightMode = mode;
    }

    public static int getDefaultNightMode() {
        return defaultNightMode;
    }

    public void setLocalNightMode(int mode) {
        localNightMode = mode;
    }

    public int getLocalNightMode() {
        return localNightMode;
    }

    public void applyDayNight() {
    }

    public void onCreate(Bundle savedInstanceState) {
    }

    public void onDestroy() {
    }

    public ActionBar getSupportActionBar() {
        return actionBar;
    }

    public void setSupportActionBar(androidx.appcompat.widget.Toolbar toolbar) {
        if (toolbar != null) {
            actionBar.setTitle(toolbar.getTitle());
        }
    }

    public void setContentView(int resId) {
        if (activity != null) {
            activity.setContentView(resId);
        }
    }

    public void setContentView(View view) {
        if (activity != null) {
            activity.setContentView(view);
        }
    }

    public void setContentView(View view, ViewGroup.LayoutParams lp) {
        if (activity != null) {
            activity.setContentView(view, lp);
        }
    }

    public View findViewById(int id) {
        return activity == null ? null : activity.findViewById(id);
    }

    public Context getContext() {
        return activity;
    }

    public void setTheme(int themeResId) {
        if (activity != null) {
            activity.setTheme(themeResId);
        }
    }

    public void invalidateOptionsMenu() {
        if (activity != null) {
            activity.invalidateOptionsMenu();
        }
    }
}
