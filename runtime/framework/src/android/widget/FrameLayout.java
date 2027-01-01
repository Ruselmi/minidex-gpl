package android.widget;

import android.content.Context;
import android.view.ViewGroup;

public class FrameLayout extends ViewGroup {
    public FrameLayout(Context context) {
        super(context);
    }

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public int gravity = -1;

        public LayoutParams(android.content.Context c, android.util.AttributeSet attrs) {
            super(-2, -2);
        }

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(int width, int height, int gravity) {
            super(width, height);
            this.gravity = gravity;
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
        }

        public LayoutParams(ViewGroup.MarginLayoutParams source) {
            super(source);
        }
    }

    public int computeHorizontalScrollExtent() { return 0; }
    public int computeHorizontalScrollOffset() { return 0; }
    public int computeHorizontalScrollRange() { return 0; }
    public int computeVerticalScrollExtent() { return 0; }
    public int computeVerticalScrollOffset() { return 0; }
    public void dispatchDraw(android.graphics.Canvas p0) {}
    public boolean dispatchKeyEvent(android.view.KeyEvent p0) { return false; }
    public boolean drawChild(android.graphics.Canvas p0, android.view.View p1, long p2) { return false; }
    public void endViewTransition(android.view.View p0) {}
    public boolean fitSystemWindows(android.graphics.Rect p0) { return false; }
    public android.widget.FrameLayout.LayoutParams generateDefaultLayoutParams() { return null; }
    public void onConfigurationChanged(android.content.res.Configuration p0) {}
    public int[] onCreateDrawableState(int p0) { return null; }
    public void onFinishInflate() {}
    public boolean onHoverEvent(android.view.MotionEvent p0) { return false; }
    public void onInitializeAccessibilityEvent(android.view.accessibility.AccessibilityEvent p0) {}
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public void onScrollChanged(int p0, int p1, int p2, int p3) {}
    public void onSizeChanged(int p0, int p1, int p2, int p3) {}
    public void onVisibilityChanged(android.view.View p0, int p1) {}
    public void onWindowFocusChanged(boolean p0) {}
    public void onWindowVisibilityChanged(int p0) {}
    public void removeViewsInLayout(int p0, int p1) {}
    public void requestChildFocus(android.view.View p0, android.view.View p1) {}
    public android.view.ActionMode startActionModeForChild(android.view.View p0, android.view.ActionMode.Callback p1, int p2) { return null; }
    public void startViewTransition(android.view.View p0) {}
    public boolean verifyDrawable(android.graphics.drawable.Drawable p0) { return false; }
}
