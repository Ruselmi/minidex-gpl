package android.view;

import android.view.accessibility.AccessibilityEvent;

public interface ViewParent {
    ViewParent getParent();

    boolean isLayoutRequested();

    void requestLayout();

    void requestDisallowInterceptTouchEvent(boolean disallowIntercept);

    void notifySubtreeAccessibilityStateChanged(View child, View source, int changeType);

    boolean requestSendAccessibilityEvent(View child, AccessibilityEvent event);

    boolean onStartNestedScroll(View child, View target, int nestedScrollAxes);

    void onNestedScrollAccepted(View child, View target, int nestedScrollAxes);

    void onStopNestedScroll(View target);

    void onNestedScroll(View target, int dxConsumed, int dyConsumed, int dxUnconsumed, int dyUnconsumed);

    void onNestedPreScroll(View target, int dx, int dy, int[] consumed);

    boolean onNestedFling(View target, float velocityX, float velocityY, boolean consumed);

    boolean onNestedPreFling(View target, float velocityX, float velocityY);
}
