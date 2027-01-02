package androidx.core.view;

import android.view.View;
import android.view.Window;

public class WindowInsetsControllerCompat {
    public static final int APPEARANCE_LIGHT_STATUS_BARS = 8;
    public static final int APPEARANCE_LIGHT_NAVIGATION_BARS = 16;

    private final Window window;
    private int appearance;
    private int behavior;

    public WindowInsetsControllerCompat(Window window, View view) {
        this.window = window;
    }

    public void show(int types) {
        android.view.WindowInsetsController controller = getController();
        if (controller != null) {
            controller.show(types);
        }
    }

    public void hide(int types) {
        android.view.WindowInsetsController controller = getController();
        if (controller != null) {
            controller.hide(types);
        }
    }

    public void setSystemBarsAppearance(int appearance, int mask) {
        this.appearance = (this.appearance & ~mask) | (appearance & mask);
        android.view.WindowInsetsController controller = getController();
        if (controller != null) {
            controller.setSystemBarsAppearance(appearance, mask);
        }
    }

    public int getSystemBarsAppearance() {
        android.view.WindowInsetsController controller = getController();
        if (controller != null) {
            return controller.getSystemBarsAppearance();
        }
        return appearance;
    }

    public void setSystemBarsBehavior(int behavior) {
        this.behavior = behavior;
        android.view.WindowInsetsController controller = getController();
        if (controller != null) {
            controller.setSystemBarsBehavior(behavior);
        }
    }

    public boolean isAppearanceLightStatusBars() {
        return (getSystemBarsAppearance() & APPEARANCE_LIGHT_STATUS_BARS) != 0;
    }

    public void setAppearanceLightStatusBars(boolean isLight) {
        setSystemBarsAppearance(isLight ? APPEARANCE_LIGHT_STATUS_BARS : 0, APPEARANCE_LIGHT_STATUS_BARS);
    }

    public boolean isAppearanceLightNavigationBars() {
        return (getSystemBarsAppearance() & APPEARANCE_LIGHT_NAVIGATION_BARS) != 0;
    }

    public void setAppearanceLightNavigationBars(boolean isLight) {
        setSystemBarsAppearance(isLight ? APPEARANCE_LIGHT_NAVIGATION_BARS : 0, APPEARANCE_LIGHT_NAVIGATION_BARS);
    }

    private android.view.WindowInsetsController getController() {
        return window == null ? null : window.getInsetsController();
    }
}
