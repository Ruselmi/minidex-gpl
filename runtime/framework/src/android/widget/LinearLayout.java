package android.widget;

import android.content.Context;
import android.view.ViewGroup;

public class LinearLayout extends ViewGroup {
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;

    private int orientation = VERTICAL;

    public LinearLayout(Context context) {
        super(context);
    }

    public void setOrientation(int orientation) {
        this.orientation = orientation;
    }

    public int getOrientation() {
        return orientation;
    }

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public float weight;
        public int gravity = -1;

        public LayoutParams(android.content.Context c, android.util.AttributeSet attrs) {
            super(-2, -2);
        }

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(int width, int height, float weight) {
            super(width, height);
            this.weight = weight;
        }

        public LayoutParams(ViewGroup.LayoutParams p) {
            super(p);
        }

        public LayoutParams(ViewGroup.MarginLayoutParams source) {
            super(source);
        }

        public LayoutParams(LayoutParams source) {
            super(source);
            this.weight = source.weight;
            this.gravity = source.gravity;
        }
    }

    public void dispatchDraw(android.graphics.Canvas p0) {}
    public void dispatchProvideAutofillStructure(android.view.ViewStructure p0, int p1) {}
    public void dispatchRestoreInstanceState(android.util.SparseArray p0) {}
    public boolean fitSystemWindows(android.graphics.Rect p0) { return false; }
    public android.view.autofill.AutofillId getAutofillId() { return null; }
    public void onConfigurationChanged(android.content.res.Configuration p0) {}
    public int[] onCreateDrawableState(int p0) { return null; }
    public void onFinishInflate() {}
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public void onProvideAutofillStructure(android.view.ViewStructure p0, int p1) {}
    public void onProvideAutofillVirtualStructure(android.view.ViewStructure p0, int p1) {}
    public void onRtlPropertiesChanged(int p0) {}
    public void onViewRemoved(android.view.View p0) {}
    public void setGravity(int p0) {}
    public void setKeyboardNavigationCluster(boolean p0) {}
    public boolean verifyDrawable(android.graphics.drawable.Drawable p0) { return false; }
}
