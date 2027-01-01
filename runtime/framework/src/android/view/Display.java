package android.view;

import android.graphics.Point;
import android.graphics.Rect;
import android.util.DisplayMetrics;

public final class Display {
    private final int displayId;

    public Display() {
        this.displayId = 0;
    }

    public int getDisplayId() {
        return displayId;
    }

    public int getRotation() {
        return 0;
    }

    public int getWidth() {
        return 1080;
    }

    public int getHeight() {
        return 1920;
    }

    public void getSize(Point outSize) {
        if (outSize != null) {
            outSize.set(1080, 1920);
        }
    }

    public void getRealSize(Point outSize) {
        getSize(outSize);
    }

    public void getCurrentSizeRange(Point outSmallestSize, Point outLargestSize) {
        if (outSmallestSize != null) {
            outSmallestSize.set(1080, 1920);
        }
        if (outLargestSize != null) {
            outLargestSize.set(1080, 1920);
        }
    }

    public void getRectSize(Rect outSize) {
        if (outSize != null) {
            outSize.set(0, 0, 1080, 1920);
        }
    }

    public void getMetrics(DisplayMetrics outMetrics) {
        if (outMetrics != null) {
            outMetrics.widthPixels = 1080;
            outMetrics.heightPixels = 1920;
            outMetrics.density = 3.0f;
            outMetrics.densityDpi = 480;
            outMetrics.scaledDensity = 3.0f;
        }
    }

    public void getRealMetrics(DisplayMetrics outMetrics) {
        getMetrics(outMetrics);
    }

    public String getName() {
        return "Built-in Screen";
    }

    public float getRefreshRate() {
        return 60.0f;
    }

    public long getAppVsyncOffsetNanos() {
        return 0L;
    }

    public int getState() {
        return 2;
    }

    public boolean isValid() {
        return true;
    }

    public android.view.Display.HdrCapabilities getHdrCapabilities() { return null; }
    public android.view.Display.Mode getMode() { return null; }
    public android.view.Display.Mode[] getSupportedModes() { return null; }
    public boolean isHdr() { return false; }
    public static class HdrCapabilities {
        public int[] getSupportedHdrTypes() { return null; }
    }
    public static class Mode {
        public int getPhysicalHeight() { return 0; }
        public int getPhysicalWidth() { return 0; }
        public float getRefreshRate() { return 0.0f; }
    }
}
