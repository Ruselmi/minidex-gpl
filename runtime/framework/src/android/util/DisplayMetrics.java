package android.util;

public class DisplayMetrics {
    public static final int DENSITY_LOW = 120;
    public static final int DENSITY_MEDIUM = 160;
    public static final int DENSITY_TV = 213;
    public static final int DENSITY_HIGH = 240;
    public static final int DENSITY_XHIGH = 320;
    public static final int DENSITY_XXHIGH = 480;
    public static final int DENSITY_XXXHIGH = 640;

    public static final int DENSITY_DEFAULT = DENSITY_MEDIUM;

    public int widthPixels;
    public int heightPixels;
    public float density;
    public int densityDpi;
    public float scaledDensity;
    public float xdpi;
    public float ydpi;

    public DisplayMetrics() {
        setToDefaults();
    }

    public void setToDefaults() {
        widthPixels = 1080;
        heightPixels = 1920;
        density = 2.0f;
        densityDpi = DENSITY_XHIGH;
        scaledDensity = 2.0f;
        xdpi = 320.0f;
        ydpi = 320.0f;
    }

    public void setTo(DisplayMetrics o) {
        if (o == null) {
            setToDefaults();
            return;
        }
        widthPixels = o.widthPixels;
        heightPixels = o.heightPixels;
        density = o.density;
        densityDpi = o.densityDpi;
        scaledDensity = o.scaledDensity;
        xdpi = o.xdpi;
        ydpi = o.ydpi;
    }

    public float density() {
        return density;
    }

    @Override
    public String toString() {
        return "DisplayMetrics{density=" + density + ", width=" + widthPixels
                + ", height=" + heightPixels + ", scaledDensity=" + scaledDensity
                + ", xdpi=" + xdpi + ", ydpi=" + ydpi + "}";
    }
}
