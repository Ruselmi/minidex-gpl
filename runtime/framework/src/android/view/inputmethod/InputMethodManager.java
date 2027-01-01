package android.view.inputmethod;

import android.os.IBinder;
import android.view.View;

public class InputMethodManager {
    public static final int SHOW_IMPLICIT = 0x0001;
    public static final int SHOW_FORCED = 0x0002;
    public static final int HIDE_IMPLICIT_ONLY = 0x0001;
    public static final int HIDE_NOT_ALWAYS = 0x0002;
    public static final int RESULT_UNCHANGED_SHOWN = 0;
    public static final int RESULT_UNCHANGED_HIDDEN = 1;
    public static final int RESULT_SHOWN = 2;
    public static final int RESULT_HIDDEN = 3;

    public InputMethodManager() {}

    public boolean showSoftInput(View view, int flags) {
        return false;
    }

    public boolean hideSoftInputFromWindow(IBinder windowToken, int flags) {
        return false;
    }

    public void toggleSoftInput(int showFlags, int hideFlags) {}

    public void toggleSoftInputFromWindow(IBinder windowToken, int showFlags, int hideFlags) {}

    public boolean isActive() {
        return false;
    }

    public boolean isAcceptingText() {
        return false;
    }

    public boolean isFullscreenMode() {
        return false;
    }

    public void restartInput(View view) {}

    public void updateSelection(View view, int selStart, int selEnd, int candidatesStart, int candidatesEnd) {}

    public void hideSoftInputFromInputMethod(IBinder token, int flags) {}

    public void showSoftInputFromInputMethod(IBinder token, int flags) {}

    public boolean isActive(android.view.View p0) { return false; }
}
