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

    private boolean softInputShown;
    private boolean active;
    private View shownView;
    private IBinder shownToken;

    public InputMethodManager() {}

    public boolean showSoftInput(View view, int flags) {
        if (view == null) {
            return false;
        }
        softInputShown = true;
        active = true;
        shownView = view;
        return true;
    }

    public boolean hideSoftInputFromWindow(IBinder windowToken, int flags) {
        if (!softInputShown) {
            return false;
        }
        softInputShown = false;
        active = false;
        shownView = null;
        shownToken = windowToken;
        return true;
    }

    public void toggleSoftInput(int showFlags, int hideFlags) {
        softInputShown = !softInputShown;
        active = softInputShown;
    }

    public void toggleSoftInputFromWindow(IBinder windowToken, int showFlags, int hideFlags) {
        toggleSoftInput(showFlags, hideFlags);
    }

    public boolean isActive() {
        return active;
    }

    public boolean isActive(android.view.View p0) {
        return active && (shownView == null || shownView == p0);
    }

    public boolean isAcceptingText() {
        return active;
    }

    public boolean isFullscreenMode() {
        return false;
    }

    public boolean isInputMethodSuppressingSpellChecker() {
        return false;
    }

    public void restartInput(View view) {
        if (view != null) {
            active = true;
            shownView = view;
        }
    }

    public void updateSelection(View view, int selStart, int selEnd, int candidatesStart, int candidatesEnd) {}

    public void hideSoftInputFromInputMethod(IBinder token, int flags) {
        softInputShown = false;
        active = false;
        shownView = null;
    }

    public void showSoftInputFromInputMethod(IBinder token, int flags) {
        softInputShown = true;
        active = true;
        shownToken = token;
    }

    public boolean isSoftInputShown() {
        return softInputShown;
    }

    public View getShownView() {
        return shownView;
    }

    public IBinder getShownToken() {
        return shownToken;
    }
}
