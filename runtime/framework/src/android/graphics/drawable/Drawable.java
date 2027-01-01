package android.graphics.drawable;

import android.content.res.Resources;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.PorterDuff;
import android.graphics.Rect;

public class Drawable {
    public interface Callback {
        void invalidateDrawable(Drawable who);

        void scheduleDrawable(Drawable who, Runnable what, long when);

        void unscheduleDrawable(Drawable who, Runnable what);
    }

    public static abstract class ConstantState {
        public abstract Drawable newDrawable();

        public Drawable newDrawable(Resources res) {
            return newDrawable();
        }

        public Drawable newDrawable(Resources res, Resources.Theme theme) {
            return newDrawable(res);
        }

        public abstract int getChangingConfigurations();
    
    public boolean canApplyTheme() { return false; }
}

    private Rect bounds = new Rect();
    private int alpha = 255;
    private boolean visible = true;
    private int[] state = new int[0];
    private int level;
    private Callback callback;
    private ColorFilter colorFilter;

    public Drawable() {}

    public void setBounds(int left, int top, int right, int bottom) {
        bounds.set(left, top, right, bottom);
    }

    public void setBounds(Rect r) {
        if (r != null) {
            bounds.set(r);
        }
    }

    public Rect getBounds() {
        return bounds;
    }

    public void copyBounds(Rect boundsOut) {
        if (boundsOut != null) {
            boundsOut.set(bounds);
        }
    }

    public Rect copyBounds() {
        return new Rect(bounds);
    }

    public int getIntrinsicWidth() {
        return -1;
    }

    public int getIntrinsicHeight() {
        return -1;
    }

    public void setAlpha(int alpha) {
        this.alpha = alpha;
    }

    public int getAlpha() {
        return alpha;
    }

    public void setVisible(boolean visible, boolean restart) {
        this.visible = visible;
    }

    public boolean isVisible() {
        return visible;
    }

    public Drawable mutate() {
        return this;
    }

    public void setCallback(Callback cb) {
        this.callback = cb;
    }

    public Callback getCallback() {
        return callback;
    }

    public void invalidateSelf() {
        if (callback != null) {
            callback.invalidateDrawable(this);
        }
    }

    public void scheduleSelf(Runnable what, long when) {
        if (callback != null) {
            callback.scheduleDrawable(this, what, when);
        }
    }

    public void unscheduleSelf(Runnable what) {
        if (callback != null) {
            callback.unscheduleDrawable(this, what);
        }
    }

    public void draw(Canvas canvas) {}

    public boolean setState(int[] stateSet) {
        boolean changed = !sameState(state, stateSet);
        state = copyIntArray(stateSet);
        return changed;
    }

    public int[] getState() {
        return copyIntArray(state);
    }

    public boolean isStateful() {
        return false;
    }

    public void jumpToCurrentState() {}

    public boolean setLevel(int level) {
        this.level = level;
        return false;
    }

    public int getLevel() {
        return level;
    }

    public boolean getPadding(Rect padding) {
        if (padding != null) {
            padding.set(0, 0, 0, 0);
        }
        return false;
    }

    public void setColorFilter(ColorFilter colorFilter) {
        this.colorFilter = colorFilter;
    }

    public void setColorFilter(int color, PorterDuff.Mode mode) {
        this.colorFilter = null;
    }

    public ColorFilter getColorFilter() {
        return colorFilter;
    }

    public void clearColorFilter() {
        this.colorFilter = null;
    }

    public void setXfermode(Object xfermode) {}

    public void setFilterBitmap(boolean filter) {}

    public void setDither(boolean dither) {}

    public void setAutoMirrored(boolean mirrored) {}

    public boolean isAutoMirrored() {
        return false;
    }

    public void setHotspot(float x, float y) {}

    public void setHotspotBounds(int left, int top, int right, int bottom) {}

    public int getOpacity() {
        return -3;
    }

    public void setOpacity(int opacity) {}

    public int getChangingConfigurations() {
        return 0;
    }

    public ConstantState getConstantState() {
        return null;
    }

    public Drawable getCurrent() {
        return this;
    }

    public void applyTheme(Resources.Theme theme) {}

    public boolean canApplyTheme() {
        return false;
    }

    public boolean onLayoutDirectionChanged(int layoutDirection) {
        return false;
    }

    public int getLayoutDirection() {
        return 0;
    }

    public void setLayoutDirection(int layoutDirection) {}

    private static int[] copyIntArray(int[] src) {
        if (src == null) {
            return new int[0];
        }
        int[] out = new int[src.length];
        for (int i = 0; i < src.length; i++) {
            out[i] = src[i];
        }
        return out;
    }

    private static boolean sameState(int[] a, int[] b) {
        if (a == null || b == null) {
            return a == b;
        }
        if (a.length != b.length) {
            return false;
        }
        for (int i = 0; i < a.length; i++) {
            if (a[i] != b[i]) {
                return false;
            }
        }
        return true;
    }

    public static android.graphics.drawable.Drawable createFromStream(java.io.InputStream p0, java.lang.String p1) { return null; }
    public static android.graphics.drawable.Drawable createFromXmlInner(android.content.res.Resources p0, org.xmlpull.v1.XmlPullParser p1, android.util.AttributeSet p2, android.content.res.Resources.Theme p3) { return null; }
    public void getHotspotBounds(android.graphics.Rect p0) {}
    public int getMinimumHeight() { return 0; }
    public int getMinimumWidth() { return 0; }
    public android.graphics.Insets getOpticalInsets() { return null; }
    public void getOutline(android.graphics.Outline p0) {}
    public android.graphics.Region getTransparentRegion() { return null; }
    public void inflate(android.content.res.Resources p0, org.xmlpull.v1.XmlPullParser p1, android.util.AttributeSet p2) {}
    public void inflate(android.content.res.Resources p0, org.xmlpull.v1.XmlPullParser p1, android.util.AttributeSet p2, android.content.res.Resources.Theme p3) {}
    public void onBoundsChange(android.graphics.Rect p0) {}
    public boolean onLevelChange(int p0) { return false; }
    public boolean onStateChange(int[] p0) { return false; }
    public static int resolveOpacity(int p0, int p1) { return 0; }
    public void setChangingConfigurations(int p0) {}
    public void setTint(int p0) {}
    public void setTintList(android.content.res.ColorStateList p0) {}
    public void setTintMode(android.graphics.PorterDuff.Mode p0) {}
}
