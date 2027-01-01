package android.view;

import android.content.Context;

public class ViewGroup extends View implements ViewParent {
    public static class LayoutParams {
        public static final int MATCH_PARENT = -1;
        public static final int FILL_PARENT = -1;
        public static final int WRAP_CONTENT = -2;

        public int width;
        public int height;

        public LayoutParams(Context context, android.util.AttributeSet attrs) {
            this.width = WRAP_CONTENT;
            this.height = WRAP_CONTENT;
        }

        public LayoutParams(int width, int height) {
            this.width = width;
            this.height = height;
        }

        public LayoutParams(LayoutParams source) {
            this.width = source != null ? source.width : WRAP_CONTENT;
            this.height = source != null ? source.height : WRAP_CONTENT;
        }
    }

    public static class MarginLayoutParams extends LayoutParams {
        public int leftMargin;
        public int topMargin;
        public int rightMargin;
        public int bottomMargin;

        public MarginLayoutParams(Context context, android.util.AttributeSet attrs) {
            super(context, attrs);
        }

        public MarginLayoutParams(int width, int height) {
            super(width, height);
        }

        public MarginLayoutParams(MarginLayoutParams source) {
            super(source);
            if (source != null) {
                this.leftMargin = source.leftMargin;
                this.topMargin = source.topMargin;
                this.rightMargin = source.rightMargin;
                this.bottomMargin = source.bottomMargin;
            }
        }

        public MarginLayoutParams(LayoutParams source) {
            super(source);
        }

        public void setMargins(int left, int top, int right, int bottom) {
            this.leftMargin = left;
            this.topMargin = top;
            this.rightMargin = right;
            this.bottomMargin = bottom;
        }
    
    public int getLayoutDirection() { return 0; }
    public int getMarginEnd() { return 0; }
    public int getMarginStart() { return 0; }
    public boolean isMarginRelative() { return false; }
    public void resolveLayoutDirection(int p0) {}
    public void setLayoutDirection(int p0) {}
    public void setMarginEnd(int p0) {}
    public void setMarginStart(int p0) {}
}

    private View[] children = new View[4];
    private int childCount;

    public ViewGroup() {}

    public ViewGroup(Context context) {
        super(context);
    }

    public ViewGroup(Context context, android.util.AttributeSet attrs) {
        super(context, attrs);
    }

    public ViewGroup(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }

    public boolean isLayoutRequested() {
        return false;
    }

    public void requestDisallowInterceptTouchEvent(boolean disallowIntercept) {}

    public void notifySubtreeAccessibilityStateChanged(View child, View source, int changeType) {}

    public boolean requestSendAccessibilityEvent(
            View child, android.view.accessibility.AccessibilityEvent event) {
        return false;
    }

    public boolean onStartNestedScroll(View child, View target, int nestedScrollAxes) {
        return false;
    }

    public void onNestedScrollAccepted(View child, View target, int nestedScrollAxes) {}

    public void onStopNestedScroll(View target) {}

    public void onNestedScroll(
            View target, int dxConsumed, int dyConsumed, int dxUnconsumed, int dyUnconsumed) {}

    public void onNestedPreScroll(View target, int dx, int dy, int[] consumed) {}

    public boolean onNestedFling(View target, float velocityX, float velocityY, boolean consumed) {
        return false;
    }

    public boolean onNestedPreFling(View target, float velocityX, float velocityY) {
        return false;
    }

    public void addView(View child) {
        addView(child, null);
    }

    public void addView(View child, LayoutParams params) {
        if (child == null) {
            return;
        }
        if (params != null) {
            child.setLayoutParams(params);
        }
        if (childCount == children.length) {
            View[] next = new View[children.length * 2];
            for (int i = 0; i < childCount; i++) {
                next[i] = children[i];
            }
            children = next;
        }
        children[childCount] = child;
        childCount++;
        child.setParent(this);
    }

    public void addView(View child, int index) {
        addView(child, index, null);
    }

    public void addView(View child, int index, LayoutParams params) {
        if (child == null) {
            return;
        }
        if (index < 0 || index > childCount) {
            index = childCount;
        }
        if (params != null) {
            child.setLayoutParams(params);
        }
        if (childCount == children.length) {
            View[] next = new View[children.length * 2];
            for (int i = 0; i < childCount; i++) {
                next[i] = children[i];
            }
            children = next;
        }
        for (int i = childCount; i > index; i--) {
            children[i] = children[i - 1];
        }
        children[index] = child;
        childCount++;
        child.setParent(this);
    }

    public void addView(View child, int width, int height) {
        addView(child, new LayoutParams(width, height));
    }

    public void updateViewLayout(View view, LayoutParams params) {
        if (view != null && params != null) {
            view.setLayoutParams(params);
        }
    }

    public void removeView(View view) {
        if (view == null) {
            return;
        }
        int index = indexOfChild(view);
        if (index >= 0) {
            removeViewAt(index);
        }
    }

    public void removeViewAt(int index) {
        if (index < 0 || index >= childCount) {
            return;
        }
        View removed = children[index];
        for (int i = index; i < childCount - 1; i++) {
            children[i] = children[i + 1];
        }
        children[childCount - 1] = null;
        childCount--;
        if (removed != null) {
            removed.setParent(null);
        }
    }

    public void removeViewInLayout(View view) {
        removeView(view);
    }

    public void removeViews(int start, int count) {
        for (int i = count - 1; i >= 0; i--) {
            removeViewAt(start + i);
        }
    }

    public void removeAllViews() {
        for (int i = childCount - 1; i >= 0; i--) {
            removeViewAt(i);
        }
    }

    public void removeAllViewsInLayout() {
        removeAllViews();
    }

    public int indexOfChild(View child) {
        for (int i = 0; i < childCount; i++) {
            if (children[i] == child) {
                return i;
            }
        }
        return -1;
    }

    public void bringChildToFront(View child) {
        int index = indexOfChild(child);
        if (index >= 0) {
            for (int i = index; i < childCount - 1; i++) {
                children[i] = children[i + 1];
            }
            children[childCount - 1] = child;
        }
    }

    public View getFocusedChild() {
        return null;
    }

    public View focusedChild() {
        return getFocusedChild();
    }

    public void setClipToPadding(boolean clipToPadding) {}

    public boolean getClipToPadding() {
        return true;
    }

    public void setClipChildren(boolean clipChildren) {}

    public boolean getClipChildren() {
        return true;
    }

    public void setDescendantFocusability(int focusability) {}

    public int getDescendantFocusability() {
        return 0;
    }

    public void setOnHierarchyChangeListener(OnHierarchyChangeListener listener) {}

    public interface OnHierarchyChangeListener {
        void onChildViewAdded(View parent, View child);

        void onChildViewRemoved(View parent, View child);
    }

    public android.view.ViewGroupOverlay getOverlay() {
        return new android.view.ViewGroupOverlay();
    }

    public static int getChildMeasureSpec(int spec, int padding, int childDimension) {
        int specMode = spec & 0xc0000000;
        int specSize = spec & 0x3fffffff;
        int size = specSize - padding;
        if (size < 0) {
            size = 0;
        }
        if (childDimension >= 0) {
            return (childDimension & 0x3fffffff) | 0x40000000;
        }
        if (childDimension == LayoutParams.MATCH_PARENT) {
            if (specMode == 0x40000000) {
                return size | 0x40000000;
            }
            if (specMode == 0x80000000) {
                return size | 0x80000000;
            }
            return 0;
        }
        if (specMode == 0x40000000) {
            return size | 0x40000000;
        }
        if (specMode == 0x80000000) {
            return size | 0x80000000;
        }
        return 0;
    }

    public void measureChild(View child, int parentWidthMeasureSpec, int parentHeightMeasureSpec) {
        if (child == null) {
            return;
        }
        int widthSpec = getChildMeasureSpec(parentWidthMeasureSpec, 0, -2);
        int heightSpec = getChildMeasureSpec(parentHeightMeasureSpec, 0, -2);
        child.measure(widthSpec, heightSpec);
    }

    public void measureChildWithMargins(View child, int parentWidthMeasureSpec, int widthUsed,
            int parentHeightMeasureSpec, int heightUsed) {
        if (child == null) {
            return;
        }
        int widthSpec = getChildMeasureSpec(parentWidthMeasureSpec, widthUsed, -2);
        int heightSpec = getChildMeasureSpec(parentHeightMeasureSpec, heightUsed, -2);
        child.measure(widthSpec, heightSpec);
    }

    public void measureChildren(int widthMeasureSpec, int heightMeasureSpec) {
        for (int i = 0; i < childCount; i++) {
            View child = children[i];
            if (child != null) {
                measureChild(child, widthMeasureSpec, heightMeasureSpec);
            }
        }
    }

    public void offsetDescendantRectToMyCoords(View descendant, android.graphics.Rect rect) {}

    public boolean isChildrenDrawingOrderEnabled() {
        return false;
    }

    public void setChildrenDrawingOrderEnabled(boolean enabled) {}

    public void requestLayout() {
        super.requestLayout();
    }

    public void onLayout(boolean changed, int l, int t, int r, int b) {}

    protected void onDetachedFromWindow() {}

    public void onAttachedToWindow() {}

    public android.os.Parcelable onSaveInstanceState() {
        return null;
    }

    public void onRestoreInstanceState(android.os.Parcelable state) {}

    public boolean onInterceptTouchEvent(android.view.MotionEvent ev) {
        return false;
    }

    public boolean onRequestSendAccessibilityEvent(View child,
            android.view.accessibility.AccessibilityEvent event) {
        return true;
    }

    protected boolean checkLayoutParams(LayoutParams p) {
        return p != null;
    }

    protected LayoutParams generateLayoutParams(LayoutParams p) {
        return p;
    }

    public LayoutParams generateLayoutParams(android.util.AttributeSet attrs) {
        return new LayoutParams(-2, -2);
    }

    public LayoutParams generateDefaultLayoutParams() {
        return new LayoutParams(-2, -2);
    }

    public int getChildCount() {
        return childCount;
    }

    public View getChildAt(int index) {
        if (index < 0 || index >= childCount) {
            return null;
        }
        return children[index];
    }

    @Override
    public View findViewById(int id) {
        if (getId() == id) {
            return this;
        }
        for (int i = 0; i < childCount; i++) {
            View hit = children[i].findViewById(id);
            if (hit != null) {
                return hit;
            }
        }
        return null;
    }

    public void addFocusables(java.util.ArrayList p0, int p1, int p2) {}
    public void attachViewToParent(android.view.View p0, int p1, android.view.ViewGroup.LayoutParams p2) {}
    public void clearFocus() {}
    public void detachViewFromParent(int p0) {}
    public void dispatchDraw(android.graphics.Canvas p0) {}
    public void dispatchFreezeSelfOnly(android.util.SparseArray p0) {}
    public void dispatchRestoreInstanceState(android.util.SparseArray p0) {}
    public void dispatchThawSelfOnly(android.util.SparseArray p0) {}
    public boolean drawChild(android.graphics.Canvas p0, android.view.View p1, long p2) { return false; }
    public void drawableHotspotChanged(float p0, float p1) {}
    public void endViewTransition(android.view.View p0) {}
    public boolean fitSystemWindows(android.graphics.Rect p0) { return false; }
    public android.view.View focusSearch(android.view.View p0, int p1) { return null; }
    public void focusableViewAvailable(android.view.View p0) {}
    public void forceLayout() {}
    public int getChildDrawingOrder(int p0, int p1) { return 0; }
    public android.animation.LayoutTransition getLayoutTransition() { return null; }
    public int getNestedScrollAxes() { return 0; }
    public boolean isTransitionGroup() { return false; }
    public void offsetRectIntoDescendantCoords(android.view.View p0, android.graphics.Rect p1) {}
    public void onConfigurationChanged(android.content.res.Configuration p0) {}
    public int[] onCreateDrawableState(int p0) { return null; }
    public void onFinishInflate() {}
    public boolean onHoverEvent(android.view.MotionEvent p0) { return false; }
    public void onInitializeAccessibilityEvent(android.view.accessibility.AccessibilityEvent p0) {}
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public boolean onRequestFocusInDescendants(int p0, android.graphics.Rect p1) { return false; }
    public void onRtlPropertiesChanged(int p0) {}
    public void onSizeChanged(int p0, int p1, int p2, int p3) {}
    public void onViewAdded(android.view.View p0) {}
    public void onViewRemoved(android.view.View p0) {}
    public void onVisibilityChanged(android.view.View p0, int p1) {}
    public void onWindowFocusChanged(boolean p0) {}
    public void onWindowSystemUiVisibilityChanged(int p0) {}
    public void onWindowVisibilityChanged(int p0) {}
    public boolean performAccessibilityAction(int p0, android.os.Bundle p1) { return false; }
    public void removeDetachedView(android.view.View p0, boolean p1) {}
    public void requestChildFocus(android.view.View p0, android.view.View p1) {}
    public boolean requestChildRectangleOnScreen(android.view.View p0, android.graphics.Rect p1, boolean p2) { return false; }
    public boolean requestFocus(int p0, android.graphics.Rect p1) { return false; }
    public void saveAttributeDataForStyleable(android.content.Context p0, int[] p1, android.util.AttributeSet p2, android.content.res.TypedArray p3, int p4, int p5) {}
    public void scheduleLayoutAnimation() {}
    public void setAddStatesFromChildren(boolean p0) {}
    public void setChildrenDrawingCacheEnabled(boolean p0) {}
    public void setLayoutAnimation(android.view.animation.LayoutAnimationController p0) {}
    public void setLayoutTransition(android.animation.LayoutTransition p0) {}
    public void setTouchscreenBlocksFocus(boolean p0) {}
    public void setTransitionGroup(boolean p0) {}
    public void startViewTransition(android.view.View p0) {}
    public void suppressLayout(boolean p0) {}
    public java.lang.String toString() { return null; }
    public boolean verifyDrawable(android.graphics.drawable.Drawable p0) { return false; }
}
