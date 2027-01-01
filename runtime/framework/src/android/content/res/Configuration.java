package android.content.res;

public class Configuration {
    public static final int SCREENLAYOUT_SIZE_MASK = 0x0f;
    public static final int SCREENLAYOUT_SIZE_UNDEFINED = 0x00;
    public static final int SCREENLAYOUT_SIZE_SMALL = 0x01;
    public static final int SCREENLAYOUT_SIZE_NORMAL = 0x02;
    public static final int SCREENLAYOUT_SIZE_LARGE = 0x03;
    public static final int SCREENLAYOUT_SIZE_XLARGE = 0x04;
    public static final int SCREENLAYOUT_LONG_MASK = 0x30;
    public static final int SCREENLAYOUT_LONG_UNDEFINED = 0x00;
    public static final int SCREENLAYOUT_LONG_NO = 0x10;
    public static final int SCREENLAYOUT_LONG_YES = 0x20;
    public static final int UI_MODE_TYPE_MASK = 0x0f;
    public static final int UI_MODE_TYPE_UNDEFINED = 0x00;
    public static final int UI_MODE_TYPE_NORMAL = 0x01;
    public static final int UI_MODE_TYPE_DESK = 0x02;
    public static final int UI_MODE_TYPE_CAR = 0x03;
    public static final int UI_MODE_TYPE_TELEVISION = 0x04;
    public static final int UI_MODE_TYPE_APPLIANCE = 0x05;
    public static final int UI_MODE_TYPE_WATCH = 0x06;
    public static final int UI_MODE_NIGHT_MASK = 0x30;
    public static final int UI_MODE_NIGHT_UNDEFINED = 0x00;
    public static final int UI_MODE_NIGHT_NO = 0x10;
    public static final int UI_MODE_NIGHT_YES = 0x20;
    public static final int KEYBOARD_UNDEFINED = 0;
    public static final int KEYBOARD_NOKEYS = 1;
    public static final int KEYBOARD_QWERTY = 2;
    public static final int KEYBOARD_12KEY = 3;
    public static final int KEYBOARDHIDDEN_UNDEFINED = 0;
    public static final int KEYBOARDHIDDEN_NO = 1;
    public static final int KEYBOARDHIDDEN_YES = 2;
    public static final int NAVIGATION_UNDEFINED = 0;
    public static final int NAVIGATION_NONAV = 1;
    public static final int NAVIGATION_DPAD = 2;
    public static final int NAVIGATION_TRACKBALL = 3;
    public static final int NAVIGATION_WHEEL = 4;
    public static final int TOUCHSCREEN_UNDEFINED = 0;
    public static final int TOUCHSCREEN_NOTOUCH = 1;
    public static final int TOUCHSCREEN_STYLUS = 2;
    public static final int TOUCHSCREEN_FINGER = 3;
    public static final int DENSITY_DPI_UNDEFINED = 0;
    public static final int DENSITY_DPI_ANY = 0xfffe;
    public static final int DENSITY_DPI_NONE = 0xffff;
    public static final int ORIENTATION_UNDEFINED = 0;
    public static final int ORIENTATION_PORTRAIT = 1;
    public static final int ORIENTATION_LANDSCAPE = 2;

    public static final int SCREENLAYOUT_UNDEFINED = 0;

    public java.util.Locale locale = java.util.Locale.getDefault();
    public int mcc = 0;
    public int mnc = 0;
    public int touchscreen = 0;
    public int navigationHidden = 0;
    public int colorMode = 0;
    public int fontWeightAdjustment = 0;
    public int hardKeyboardHidden = 1;
    public int orientation = ORIENTATION_PORTRAIT;
    public int densityDpi = 160;
    public int screenWidthDp = 320;
    public int screenHeightDp = 480;
    public int smallestScreenWidthDp = 320;
    public int screenLayout = SCREENLAYOUT_UNDEFINED;
    public int uiMode = 0;
    public int keyboard = 0;
    public int keyboardHidden = 1;
    public int navigation = 0;
    public float fontScale = 1.0f;

    private android.os.LocaleList locales =
            new android.os.LocaleList(new java.util.Locale[] { java.util.Locale.getDefault() });

    public Configuration() {}

    public Configuration(Configuration other) {
        setTo(other);
    }

    public void setTo(Configuration other) {
        if (other == null) {
            return;
        }
        locale = other.locale;
        mcc = other.mcc;
        mnc = other.mnc;
        touchscreen = other.touchscreen;
        navigationHidden = other.navigationHidden;
        colorMode = other.colorMode;
        fontWeightAdjustment = other.fontWeightAdjustment;
        hardKeyboardHidden = other.hardKeyboardHidden;
        orientation = other.orientation;
        densityDpi = other.densityDpi;
        screenWidthDp = other.screenWidthDp;
        screenHeightDp = other.screenHeightDp;
        smallestScreenWidthDp = other.smallestScreenWidthDp;
        screenLayout = other.screenLayout;
        uiMode = other.uiMode;
        keyboard = other.keyboard;
        keyboardHidden = other.keyboardHidden;
        navigation = other.navigation;
        fontScale = other.fontScale;
    }

    public void updateFrom(Configuration delta) {
        setTo(delta);
    }

    public int getLayoutDirection() {
        return 0;
    }

    public java.util.Locale getLocale() {
        return locale != null ? locale : java.util.Locale.getDefault();
    }

    public android.os.LocaleList getLocales() {
        return locales;
    }

    public void setLocales(android.os.LocaleList locales) {
        if (locales != null) {
            this.locales = locales;
        }
    }

    public void setLocale(java.util.Locale locale) {
        if (locale != null) {
            this.locales = new android.os.LocaleList(new java.util.Locale[] { locale });
        }
    }

    public void setLayoutDirection(java.util.Locale locale) {}

    public int diff(Configuration delta) {
        if (delta == null || equals(delta)) {
            return 0;
        }
        int changed = 0;
        if (orientation != delta.orientation) {
            changed |= 0x0080;
        }
        if (densityDpi != delta.densityDpi) {
            changed |= 0x0400;
        }
        if (screenWidthDp != delta.screenWidthDp || screenHeightDp != delta.screenHeightDp) {
            changed |= 0x0200;
        }
        return changed;
    }

    public boolean equals(Configuration other) {
        if (this == other) {
            return true;
        }
        if (other == null) {
            return false;
        }
        return orientation == other.orientation
                && densityDpi == other.densityDpi
                && screenWidthDp == other.screenWidthDp
                && screenHeightDp == other.screenHeightDp
                && smallestScreenWidthDp == other.smallestScreenWidthDp
                && screenLayout == other.screenLayout
                && uiMode == other.uiMode
                && keyboard == other.keyboard
                && keyboardHidden == other.keyboardHidden
                && navigation == other.navigation
                && fontScale == other.fontScale;
    }
}
