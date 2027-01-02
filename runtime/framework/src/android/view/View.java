package android.view;

import android.content.Context;

public class View {
    public static final int VISIBLE = 0;
    public static final int INVISIBLE = 4;
    public static final int GONE = 8;

    public interface OnClickListener {
        void onClick(View v);
    }

    public interface OnTouchListener {
        boolean onTouch(View v, MotionEvent event);
    }

    public interface OnLongClickListener {
        boolean onLongClick(View v);
    }

    public interface OnKeyListener {
        boolean onKey(View v, int keyCode, android.view.KeyEvent event);
    }

    public interface OnFocusChangeListener {
        void onFocusChange(View v, boolean hasFocus);
    }

    public interface OnAttachStateChangeListener {
        void onViewAttachedToWindow(View v);

        void onViewDetachedFromWindow(View v);
    }

    public interface OnLayoutChangeListener {
        void onLayoutChange(
                View v, int left, int top, int right, int bottom,
                int oldLeft, int oldTop, int oldRight, int oldBottom);
    }

    public interface OnApplyWindowInsetsListener {
        WindowInsets onApplyWindowInsets(View v, WindowInsets insets);
    }

    private Context context;
    private int id;
    private int visibility = VISIBLE;
    private boolean enabled = true;
    private OnClickListener clickListener;
    private OnTouchListener touchListener;
    private Object tag;
    private ViewGroup.LayoutParams layoutParams;
    private ViewParent parent;
    private ViewTreeObserver viewTreeObserver;
    private int measuredWidth;
    private int measuredHeight;
    private int measuredState;
    private int left;
    private int top;
    private int right;
    private int bottom;
    private android.graphics.drawable.Drawable background;
    private android.graphics.drawable.Drawable foreground;
    private int scrollX;
    private int scrollY;
    private float alpha = 1.0f;
    private float translationX;
    private float translationY;
    private float translationZ;
    private float rotation;
    private float scaleX = 1.0f;
    private float scaleY = 1.0f;
    private float elevation;
    private boolean clickable;
    private boolean longClickable;
    private boolean selected;
    private boolean pressed;
    private boolean focused;
    private boolean focusable;
    private boolean activated;
    private boolean attached;
    private boolean layoutRequested;
    private boolean willNotDraw;
    private int systemUiVisibility;
    private int layerType;
    private CharSequence contentDescription;
    private OnLongClickListener longClickListener;
    private OnKeyListener keyListener;
    private OnFocusChangeListener focusChangeListener;
    private android.util.SparseArray<Object> keyedTags;
    private android.view.animation.Animation animation;
    private ViewPropertyAnimator propertyAnimator;
    private OnApplyWindowInsetsListener applyWindowInsetsListener;

    public View() {}

    public View(Context context) {
        this.context = context;
    }

    public View(Context context, android.util.AttributeSet attrs) {
        this.context = context;
    }

    public View(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        this.context = context;
    }

    public Context getContext() {
        return context;
    }

    public ViewParent getParent() {
        return parent;
    }

    void setParent(ViewParent parent) {
        this.parent = parent;
    }

    public ViewTreeObserver getViewTreeObserver() {
        if (viewTreeObserver == null) {
            viewTreeObserver = new ViewTreeObserver();
        }
        return viewTreeObserver;
    }

    public void setId(int id) {
        this.id = id;
    }

    public int getId() {
        return id;
    }

    public void setVisibility(int visibility) {
        this.visibility = visibility;
    }

    public int getVisibility() {
        return visibility;
    }

    public void setEnabled(boolean enabled) {
        this.enabled = enabled;
    }

    public boolean isEnabled() {
        return enabled;
    }

    public void setOnClickListener(OnClickListener listener) {
        this.clickListener = listener;
    }

    public void setOnTouchListener(OnTouchListener listener) {
        this.touchListener = listener;
    }

    public OnTouchListener getOnTouchListener() {
        return touchListener;
    }

    public boolean dispatchTouchEvent(MotionEvent event) {
        return touchListener != null && touchListener.onTouch(this, event);
    }

    public boolean performClick() {
        if (clickListener != null) {
            clickListener.onClick(this);
            return true;
        }
        return false;
    }

    public View findViewById(int id) {
        return this.id == id ? this : null;
    }

    public void setTag(Object tag) {
        this.tag = tag;
    }

    public Object getTag() {
        return tag;
    }

    public void setLayoutParams(ViewGroup.LayoutParams params) {
        this.layoutParams = params;
    }

    public ViewGroup.LayoutParams getLayoutParams() {
        return layoutParams;
    }

    public void setBackgroundColor(int color) {}
    public void setPadding(int left, int top, int right, int bottom) {}
    public int getPaddingLeft() {
        return 0;
    }
    public int getPaddingTop() {
        return 0;
    }
    public int getPaddingRight() {
        return 0;
    }
    public int getPaddingBottom() {
        return 0;
    }
    public int getLeft() {
        return left;
    }
    public int getTop() {
        return top;
    }
    public int getRight() {
        return right;
    }
    public int getBottom() {
        return bottom;
    }
    public int getWidth() {
        return right - left;
    }
    public int getHeight() {
        return bottom - top;
    }
    public void setMinimumHeight(int minHeight) {}
    public void setMinimumWidth(int minWidth) {}
    public void setBackgroundResource(int resid) {}
    public void requestLayout() {}
    public void invalidate() {}
    public void postInvalidate() {}
    public boolean post(Runnable action) {
        if (action != null) {
            action.run();
        }
        return true;
    }
    public boolean postDelayed(Runnable action, long delayMillis) {
        return post(action);
    }
    public android.os.IBinder getWindowToken() {
        return null;
    }

    public static class MeasureSpec {
        public static final int UNSPECIFIED = 0;
        public static final int EXACTLY = 1073741824;
        public static final int AT_MOST = -2147483648;
        private static final int MODE_SHIFT = 30;
        private static final int MODE_MASK = 0xc0000000;

        public static int makeMeasureSpec(int size, int mode) {
            return (size & 0x3fffffff) | mode;
        }

        public static int makeSafeMeasureSpec(int size, int mode) {
            return makeMeasureSpec(size, mode);
        }

        public static int getMode(int measureSpec) {
            return measureSpec & MODE_MASK;
        }

        public static int getSize(int measureSpec) {
            return measureSpec & 0x3fffffff;
        }

        public static String toString(int measureSpec) {
            return "MeasureSpec:" + getSize(measureSpec) + ":" + getMode(measureSpec);
        }
    }

    public int getMeasuredWidth() {
        return measuredWidth;
    }

    public int getMeasuredHeight() {
        return measuredHeight;
    }

    public int getMeasuredState() {
        return measuredState;
    }

    public void setMeasuredDimension(int measuredWidth, int measuredHeight) {
        this.measuredWidth = measuredWidth;
        this.measuredHeight = measuredHeight;
    }

    public android.content.res.Resources getResources() {
        if (context != null) {
            return context.getResources();
        }
        return new android.content.res.Resources();
    }

    public android.graphics.drawable.Drawable getBackground() {
        return background;
    }

    public void setBackground(android.graphics.drawable.Drawable background) {
        this.background = background;
    }

    public void setBackgroundDrawable(android.graphics.drawable.Drawable background) {
        this.background = background;
    }

    public android.graphics.drawable.Drawable getForeground() {
        return foreground;
    }

    public void setForeground(android.graphics.drawable.Drawable foreground) {
        this.foreground = foreground;
    }

    public int getScrollX() {
        return scrollX;
    }

    public int getScrollY() {
        return scrollY;
    }

    public void scrollBy(int x, int y) {
        scrollX += x;
        scrollY += y;
    }

    public void scrollTo(int x, int y) {
        scrollX = x;
        scrollY = y;
    }

    public void setAlpha(float alpha) {
        this.alpha = alpha;
    }

    public float getAlpha() {
        return alpha;
    }

    public void measure(int widthMeasureSpec, int heightMeasureSpec) {
        onMeasure(widthMeasureSpec, heightMeasureSpec);
    }

    public void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        setMeasuredDimension(
                getDefaultSize(getSuggestedMinimumWidth(), widthMeasureSpec),
                getDefaultSize(getSuggestedMinimumHeight(), heightMeasureSpec));
    }

    public void layout(int l, int t, int r, int b) {
        boolean changed = left != l || top != t || right != r || bottom != b;
        left = l;
        top = t;
        right = r;
        bottom = b;
        onLayout(changed, l, t, r, b);
    }

    public boolean removeCallbacks(Runnable action) {
        return action != null;
    }

    public int[] getDrawableState() {
        return new int[0];
    }

    public void refreshDrawableState() {}

    public void drawableStateChanged() {}

    public void setTag(int key, Object tag) {
        if (keyedTags == null) {
            keyedTags = new android.util.SparseArray<Object>();
        }
        keyedTags.put(key, tag);
    }

    public Object getTag(int key) {
        if (keyedTags == null) {
            return null;
        }
        return keyedTags.get(key);
    }

    public void setContentDescription(CharSequence contentDescription) {
        this.contentDescription = contentDescription;
    }

    public CharSequence getContentDescription() {
        return contentDescription;
    }

    public void setTranslationX(float translationX) {
        this.translationX = translationX;
    }

    public float getTranslationX() {
        return translationX;
    }

    public void setTranslationY(float translationY) {
        this.translationY = translationY;
    }

    public float getTranslationY() {
        return translationY;
    }

    public void setTranslationZ(float translationZ) {
        this.translationZ = translationZ;
    }

    public float getTranslationZ() {
        return translationZ;
    }

    public void setElevation(float elevation) {
        this.elevation = elevation;
    }

    public float getElevation() {
        return elevation;
    }

    public float getZ() {
        return elevation + translationZ;
    }

    public void setRotation(float rotation) {
        this.rotation = rotation;
    }

    public float getRotation() {
        return rotation;
    }

    public void setScaleX(float scaleX) {
        this.scaleX = scaleX;
    }

    public float getScaleX() {
        return scaleX;
    }

    public void setScaleY(float scaleY) {
        this.scaleY = scaleY;
    }

    public float getScaleY() {
        return scaleY;
    }

    public float getX() {
        return getLeft() + translationX;
    }

    public float getY() {
        return getTop() + translationY;
    }

    public ViewPropertyAnimator animate() {
        if (propertyAnimator == null) {
            propertyAnimator = new ViewPropertyAnimator(this);
        }
        return propertyAnimator;
    }

    public void getLocationOnScreen(int[] outLocation) {
        if (outLocation != null && outLocation.length >= 2) {
            outLocation[0] = getLeft();
            outLocation[1] = getTop();
        }
    }

    public void getLocationInWindow(int[] outLocation) {
        getLocationOnScreen(outLocation);
    }

    public void setWillNotDraw(boolean willNotDraw) {
        this.willNotDraw = willNotDraw;
    }

    public boolean getWillNotDraw() {
        return willNotDraw;
    }

    public void setClickable(boolean clickable) {
        this.clickable = clickable;
    }

    public boolean isClickable() {
        return clickable;
    }

    public void setLongClickable(boolean longClickable) {
        this.longClickable = longClickable;
    }

    public boolean isLongClickable() {
        return longClickable;
    }

    public void setOnLongClickListener(OnLongClickListener listener) {
        this.longClickListener = listener;
    }

    public boolean performLongClick() {
        return longClickListener != null && longClickListener.onLongClick(this);
    }

    public void setOnKeyListener(OnKeyListener listener) {
        this.keyListener = listener;
    }

    public void setOnFocusChangeListener(OnFocusChangeListener listener) {
        this.focusChangeListener = listener;
    }

    public void setSelected(boolean selected) {
        this.selected = selected;
    }

    public boolean isSelected() {
        return selected;
    }

    public void setPressed(boolean pressed) {
        this.pressed = pressed;
    }

    public boolean isPressed() {
        return pressed;
    }

    public void setActivated(boolean activated) {
        this.activated = activated;
    }

    public boolean isActivated() {
        return activated;
    }

    public void setFocusable(boolean focusable) {
        this.focusable = focusable;
    }

    public boolean isFocusable() {
        return focusable;
    }

    public boolean requestFocus() {
        focused = true;
        if (focusChangeListener != null) {
            focusChangeListener.onFocusChange(this, true);
        }
        return true;
    }

    public boolean requestFocus(int direction) {
        return requestFocus();
    }

    public boolean hasFocus() {
        return focused;
    }

    public boolean isFocused() {
        return focused;
    }

    public boolean hasFocusable() {
        return focusable || isFocusable();
    }

    public View findFocus() {
        return focused ? this : null;
    }

    public void offsetTopAndBottom(int offset) {}

    public void offsetLeftAndRight(int offset) {}

    public boolean canScrollVertically(int direction) {
        return false;
    }

    public boolean canScrollHorizontally(int direction) {
        return false;
    }

    public boolean isInEditMode() {
        return false;
    }

    public static int combineMeasuredStates(int curState, int newState) {
        return curState | newState;
    }

    public static int resolveSize(int size, int measureSpec) {
        int specMode = MeasureSpec.getMode(measureSpec);
        int specSize = MeasureSpec.getSize(measureSpec);
        if (specMode == MeasureSpec.AT_MOST) {
            return size < specSize ? size : specSize;
        }
        if (specMode == MeasureSpec.EXACTLY) {
            return specSize;
        }
        return size;
    }

    public static int resolveSizeAndState(int size, int measureSpec, int childMeasuredState) {
        int result = resolveSize(size, measureSpec);
        if (MeasureSpec.getMode(measureSpec) == MeasureSpec.AT_MOST && size > MeasureSpec.getSize(measureSpec)) {
            result |= MEASURED_STATE_TOO_SMALL;
        }
        return result | (childMeasuredState & MEASURED_STATE_MASK);
    }

    public static int getDefaultSize(int size, int measureSpec) {
        int specMode = MeasureSpec.getMode(measureSpec);
        int specSize = MeasureSpec.getSize(measureSpec);
        if (specMode == MeasureSpec.UNSPECIFIED) {
            return size;
        }
        return specSize;
    }

    public static int generateViewId() {
        return 1;
    }

    public static int[] mergeDrawableStates(int[] baseState, int[] additionalState) {
        if (baseState == null) {
            return additionalState != null ? additionalState : new int[0];
        }
        return baseState;
    }

    public boolean isShown() {
        return getVisibility() == VISIBLE;
    }

    public View getRootView() {
        View current = this;
        while (current.getParent() instanceof View) {
            current = (View) current.getParent();
        }
        return current;
    }

    public boolean isAttachedToWindow() {
        return attached;
    }

    void setAttachedToWindow(boolean attached) {
        this.attached = attached;
    }

    public void addOnAttachStateChangeListener(OnAttachStateChangeListener listener) {}

    public void removeOnAttachStateChangeListener(OnAttachStateChangeListener listener) {}

    public void addOnLayoutChangeListener(OnLayoutChangeListener listener) {}

    public void removeOnLayoutChangeListener(OnLayoutChangeListener listener) {}

    public void setOnApplyWindowInsetsListener(OnApplyWindowInsetsListener listener) {
        this.applyWindowInsetsListener = listener;
    }

    public WindowInsets onApplyWindowInsets(WindowInsets insets) {
        if (applyWindowInsetsListener != null) {
            WindowInsets result = applyWindowInsetsListener.onApplyWindowInsets(this, insets);
            if (result != null) {
                return result;
            }
        }
        return insets;
    }

    public int getWindowVisibility() {
        return VISIBLE;
    }

    public void getWindowVisibleDisplayFrame(android.graphics.Rect outRect) {
        if (outRect != null) {
            outRect.set(0, 0, getWidth(), getHeight());
        }
    }

    public int getSystemUiVisibility() {
        return systemUiVisibility;
    }

    public void setSystemUiVisibility(int visibility) {
        this.systemUiVisibility = visibility;
    }

    public void setFitsSystemWindows(boolean fitSystemWindows) {}

    public boolean getFitsSystemWindows() {
        return false;
    }

    public int getBaseline() {
        return -1;
    }

    public int getSuggestedMinimumWidth() {
        return getWidth();
    }

    public int getSuggestedMinimumHeight() {
        return getHeight();
    }

    public boolean getGlobalVisibleRect(android.graphics.Rect r) {
        if (r != null) {
            r.set(0, 0, getWidth(), getHeight());
        }
        return true;
    }

    public boolean getGlobalVisibleRect(android.graphics.Rect r, android.graphics.Point globalOffset) {
        return getGlobalVisibleRect(r);
    }

    public boolean getLocalVisibleRect(android.graphics.Rect r) {
        return getGlobalVisibleRect(r);
    }

    public void getDrawingRect(android.graphics.Rect outRect) {
        if (outRect != null) {
            outRect.set(0, 0, getWidth(), getHeight());
        }
    }

    public void getHitRect(android.graphics.Rect outRect) {
        getDrawingRect(outRect);
    }

    public android.graphics.Matrix getMatrix() {
        return new android.graphics.Matrix();
    }

    public boolean isLayoutRequested() {
        return layoutRequested;
    }

    public int getOverScrollMode() {
        return 0;
    }

    public void setOverScrollMode(int mode) {}

    public void setLayerType(int layerType, android.graphics.Paint paint) {
        this.layerType = layerType;
    }

    public int getLayerType() {
        return layerType;
    }

    public void playSoundEffect(int soundConstant) {}

    public void startAnimation(android.view.animation.Animation animation) {
        this.animation = animation;
        if (animation != null) {
            animation.start();
        }
    }

    public void clearAnimation() {
        if (animation != null) {
            animation.cancel();
        }
        animation = null;
    }

    public void setAnimation(android.view.animation.Animation animation) {
        this.animation = animation;
    }

    public android.view.animation.Animation getAnimation() {
        return animation;
    }

    public void invalidateOutline() {}

    public void postInvalidateOnAnimation() {}

    public void unscheduleDrawable(android.graphics.drawable.Drawable who) {}

    public void unscheduleDrawable(android.graphics.drawable.Drawable who, Runnable what) {}

    public void bringToFront() {}

    public void sendAccessibilityEvent(int eventType) {}

    public void sendAccessibilityEventUnchecked(android.view.accessibility.AccessibilityEvent event) {}

    public int getLayoutDirection() {
        return 0;
    }

    public void setLayoutDirection(int layoutDirection) {}

    public int getPaddingStart() {
        return getPaddingLeft();
    }

    public int getPaddingEnd() {
        return getPaddingRight();
    }

    public void setTextAlignment(int textAlignment) {}

    public void setSaveEnabled(boolean enabled) {}

    public void jumpDrawablesToCurrentState() {}

    public void setStateListAnimator(android.animation.StateListAnimator animator) {}

    public int getImportantForAccessibility() {
        return 0;
    }

    public void setImportantForAccessibility(int mode) {}

    public void awakenScrollBars() {}

    public boolean awakenScrollBars(int startDelay, boolean invalidate) {
        return false;
    }

    public void setDrawingCacheEnabled(boolean enabled) {}

    public boolean isDrawingCacheEnabled() {
        return false;
    }

    public void draw(android.graphics.Canvas canvas) {}

    public void onDraw(android.graphics.Canvas canvas) {}

    public boolean onTouchEvent(MotionEvent event) {
        return false;
    }

    public KeyEvent.DispatcherState getKeyDispatcherState() {
        return null;
    }

    public static final int MEASURED_SIZE_MASK = 0x00ffffff;
    public static final int MEASURED_STATE_MASK = 0xff000000;
    public static final int MEASURED_STATE_TOO_SMALL = 0x01000000;
    public static final int INVALID_POINTER = -1;
    public static final int TRANSLATION_X = 0;
    public static final int TRANSLATION_Y = 1;
    public static final int ALPHA = 2;
    public static final int NO_ID = -1;
    public static final int LAYER_TYPE_NONE = 0;
    public static final int LAYER_TYPE_SOFTWARE = 1;
    public static final int LAYER_TYPE_HARDWARE = 2;
    public static final int OVER_SCROLL_NEVER = 2;
    public static final int OVER_SCROLL_ALWAYS = 0;
    public static final int OVER_SCROLL_IF_CONTENT_SCROLLS = 1;


    public void addKeyboardNavigationClusters(java.util.Collection p0, int p1) {}
    public void addOnUnhandledKeyEventListener(android.view.View.OnUnhandledKeyEventListener p0) {}
    public void announceForAccessibility(java.lang.CharSequence p0) {}
    public void cancelDragAndDrop() {}
    public void cancelLongPress() {}
    public void cancelPendingInputEvents() {}
    public void clearFocus() {}
    public android.view.WindowInsets computeSystemWindowInsets(android.view.WindowInsets p0, android.graphics.Rect p1) { return null; }
    public android.view.accessibility.AccessibilityNodeInfo createAccessibilityNodeInfo() { return null; }
    public android.view.WindowInsets dispatchApplyWindowInsets(android.view.WindowInsets p0) { return null; }
    public void dispatchFinishTemporaryDetach() {}
    public boolean dispatchKeyShortcutEvent(android.view.KeyEvent p0) { return false; }
    public boolean dispatchNestedFling(float p0, float p1, boolean p2) { return false; }
    public boolean dispatchNestedPreFling(float p0, float p1) { return false; }
    public boolean dispatchNestedPreScroll(int p0, int p1, int[] p2, int[] p3) { return false; }
    public boolean dispatchNestedScroll(int p0, int p1, int p2, int p3, int[] p4) { return false; }
    public void dispatchProvideAutofillStructure(android.view.ViewStructure p0, int p1) {}
    public void dispatchStartTemporaryDetach() {}
    public void drawableHotspotChanged(float p0, float p1) {}
    public android.window.OnBackInvokedDispatcher findOnBackInvokedDispatcher() { return null; }
    public void forceLayout() {}
    public android.view.View.AccessibilityDelegate getAccessibilityDelegate() { return null; }
    public int getAccessibilityLiveRegion() { return 0; }
    public android.view.accessibility.AccessibilityNodeProvider getAccessibilityNodeProvider() { return null; }
    public java.lang.CharSequence getAccessibilityPaneTitle() { return null; }
    public android.os.IBinder getApplicationWindowToken() { return null; }
    public android.content.res.ColorStateList getBackgroundTintList() { return null; }
    public android.graphics.PorterDuff.Mode getBackgroundTintMode() { return null; }
    public android.graphics.Rect getClipBounds() { return null; }
    public android.view.Display getDisplay() { return null; }
    public android.graphics.Bitmap getDrawingCache() { return null; }
    public long getDrawingTime() { return 0L; }
    public java.util.ArrayList getFocusables(int p0) { return null; }
    public void getFocusedRect(android.graphics.Rect p0) {}
    public android.os.Handler getHandler() { return null; }
    public int getImportantForAutofill() { return 0; }
    public int getLabelFor() { return 0; }
    public int getMeasuredHeightAndState() { return measuredHeight; }
    public int getMeasuredWidthAndState() { return measuredWidth; }
    public int getMinimumHeight() { return 0; }
    public int getMinimumWidth() { return 0; }
    public int getNextClusterForwardId() { return 0; }
    public android.view.View.OnFocusChangeListener getOnFocusChangeListener() { return null; }
    public android.view.ViewOutlineProvider getOutlineProvider() { return null; }
    public android.view.ViewOverlay getOverlay() { return null; }
    public android.view.ViewParent getParentForAccessibility() { return null; }
    public float getPivotX() { return 0.0f; }
    public float getPivotY() { return 0.0f; }
    public java.lang.String[] getReceiveContentMimeTypes() { return null; }
    public android.view.WindowInsets getRootWindowInsets() { return null; }
    public float getRotationX() { return 0.0f; }
    public float getRotationY() { return 0.0f; }
    public int getScrollIndicators() { return 0; }
    public java.lang.CharSequence getStateDescription() { return null; }
    public android.animation.StateListAnimator getStateListAnimator() { return null; }
    public java.util.List getSystemGestureExclusionRects() { return null; }
    public int getTextAlignment() { return 0; }
    public int getTextDirection() { return 0; }
    public float getTransitionAlpha() { return 0.0f; }
    public java.lang.String getTransitionName() { return null; }
    public int getVerticalFadingEdgeLength() { return 0; }
    public android.view.WindowId getWindowId() { return null; }
    public android.view.WindowInsetsController getWindowInsetsController() { return null; }
    public int getWindowSystemUiVisibility() { return 0; }
    public boolean hasExplicitFocusable() { return false; }
    public boolean hasNestedScrollingParent() { return false; }
    public boolean hasOnClickListeners() { return false; }
    public boolean hasOverlappingRendering() { return false; }
    public boolean hasTransientState() { return false; }
    public boolean hasWindowFocus() { return false; }
    public static android.view.View inflate(android.content.Context p0, int p1, android.view.ViewGroup p2) { return null; }
    public void invalidateDrawable(android.graphics.drawable.Drawable p0) {}
    public boolean isAccessibilityHeading() { return false; }
    public boolean isFocusedByDefault() { return false; }
    public boolean isHardwareAccelerated() { return false; }
    public boolean isHovered() { return false; }
    public boolean isImportantForAccessibility() { return false; }
    public boolean isImportantForAutofill() { return false; }
    public boolean isInLayout() { return false; }
    public boolean isKeyboardNavigationCluster() { return false; }
    public boolean isLaidOut() { return false; }
    public boolean isLayoutDirectionResolved() { return false; }
    public boolean isNestedScrollingEnabled() { return false; }
    public boolean isPaddingRelative() { return false; }
    public boolean isScreenReaderFocusable() { return false; }
    public boolean isScrollContainer() { return false; }
    public android.view.View keyboardNavigationClusterSearch(android.view.View p0, int p1) { return null; }
    public void onAttachedToWindow() {}
    public boolean onCheckIsTextEditor() { return false; }
    public void onInitializeAccessibilityEvent(android.view.accessibility.AccessibilityEvent p0) {}
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public boolean onKeyDown(int p0, android.view.KeyEvent p1) { return false; }
    public void onLayout(boolean p0, int p1, int p2, int p3, int p4) {}
    public void onPopulateAccessibilityEvent(android.view.accessibility.AccessibilityEvent p0) {}
    public void onRestoreInstanceState(android.os.Parcelable p0) {}
    public android.os.Parcelable onSaveInstanceState() { return null; }
    public void onScrollChanged(int p0, int p1, int p2, int p3) {}
    public boolean performAccessibilityAction(int p0, android.os.Bundle p1) { return false; }
    public android.view.ContentInfo performReceiveContent(android.view.ContentInfo p0) { return null; }
    public void postInvalidateOnAnimation(int p0, int p1, int p2, int p3) {}
    public void postOnAnimation(java.lang.Runnable p0) {}
    public void postOnAnimationDelayed(java.lang.Runnable p0, long p1) {}
    public void removeOnUnhandledKeyEventListener(android.view.View.OnUnhandledKeyEventListener p0) {}
    public void requestApplyInsets() {}
    public void requestFitSystemWindows() {}
    public boolean requestFocus(int p0, android.graphics.Rect p1) { return false; }
    public android.view.View requireViewById(int p0) { return null; }
    public boolean restoreDefaultFocus() { return false; }
    public void restoreHierarchyState(android.util.SparseArray p0) {}
    public void saveAttributeDataForStyleable(android.content.Context p0, int[] p1, android.util.AttributeSet p2, android.content.res.TypedArray p3, int p4, int p5) {}
    public void saveHierarchyState(android.util.SparseArray p0) {}
    public void setAccessibilityDelegate(android.view.View.AccessibilityDelegate p0) {}
    public void setAccessibilityHeading(boolean p0) {}
    public void setAccessibilityLiveRegion(int p0) {}
    public void setAccessibilityPaneTitle(java.lang.CharSequence p0) {}
    public void setAutofillHints(java.lang.String[] p0) {}
    public void setBackgroundTintList(android.content.res.ColorStateList p0) {}
    public void setBackgroundTintMode(android.graphics.PorterDuff.Mode p0) {}
    public void setClipBounds(android.graphics.Rect p0) {}
    public void setClipToOutline(boolean p0) {}
    public void setDuplicateParentStateEnabled(boolean p0) {}
    public void setFocusableInTouchMode(boolean p0) {}
    public void setFocusedByDefault(boolean p0) {}
    public void setHasTransientState(boolean p0) {}
    public void setHorizontalScrollBarEnabled(boolean p0) {}
    public void setImportantForAutofill(int p0) {}
    public void setKeyboardNavigationCluster(boolean p0) {}
    public void setLabelFor(int p0) {}
    public void setLayerPaint(android.graphics.Paint p0) {}
    public void setLeftTopRightBottom(int p0, int p1, int p2, int p3) {}
    public void setNestedScrollingEnabled(boolean p0) {}
    public void setNextClusterForwardId(int p0) {}
    public void setNextFocusLeftId(int p0) {}
    public void setNextFocusRightId(int p0) {}
    public void setOnCreateContextMenuListener(android.view.View.OnCreateContextMenuListener p0) {}
    public void setOnHoverListener(android.view.View.OnHoverListener p0) {}
    public void setOnReceiveContentListener(java.lang.String[] p0, android.view.OnReceiveContentListener p1) {}
    public void setOutlineProvider(android.view.ViewOutlineProvider p0) {}
    public void setPaddingRelative(int p0, int p1, int p2, int p3) {}
    public void setPivotX(float p0) {}
    public void setPivotY(float p0) {}
    public void setPointerIcon(android.view.PointerIcon p0) {}
    public void setRotationX(float p0) {}
    public void setRotationY(float p0) {}
    public void setSaveFromParentEnabled(boolean p0) {}
    public void setScreenReaderFocusable(boolean p0) {}
    public void setScrollContainer(boolean p0) {}
    public void setScrollIndicators(int p0) {}
    public void setScrollIndicators(int p0, int p1) {}
    public void setStateDescription(java.lang.CharSequence p0) {}
    public void setSystemGestureExclusionRects(java.util.List p0) {}
    public void setTextDirection(int p0) {}
    public void setTooltipText(java.lang.CharSequence p0) {}
    public void setTouchDelegate(android.view.TouchDelegate p0) {}
    public void setTransitionAlpha(float p0) {}
    public void setTransitionName(java.lang.String p0) {}
    public void setTransitionVisibility(int p0) {}
    public void setVerticalScrollBarEnabled(boolean p0) {}
    public void setWindowInsetsAnimationCallback(android.view.WindowInsetsAnimation.Callback p0) {}
    public void setY(float p0) {}
    public void setZ(float p0) {}
    public boolean startDragAndDrop(android.content.ClipData p0, android.view.View.DragShadowBuilder p1, java.lang.Object p2, int p3) { return false; }
    public boolean startNestedScroll(int p0) { return false; }
    public void stopNestedScroll() {}
    public void transformMatrixToGlobal(android.graphics.Matrix p0) {}
    public void transformMatrixToLocal(android.graphics.Matrix p0) {}
    public void updateDragShadow(android.view.View.DragShadowBuilder p0) {}
    public boolean willNotDraw() { return false; }
    public static class AccessibilityDelegate {
        public AccessibilityDelegate() {}
        public boolean dispatchPopulateAccessibilityEvent(android.view.View p0, android.view.accessibility.AccessibilityEvent p1) { return false; }
        public android.view.accessibility.AccessibilityNodeProvider getAccessibilityNodeProvider(android.view.View p0) { return null; }
        public void onInitializeAccessibilityEvent(android.view.View p0, android.view.accessibility.AccessibilityEvent p1) {}
        public void onInitializeAccessibilityNodeInfo(android.view.View p0, android.view.accessibility.AccessibilityNodeInfo p1) {}
        public void onPopulateAccessibilityEvent(android.view.View p0, android.view.accessibility.AccessibilityEvent p1) {}
        public boolean onRequestSendAccessibilityEvent(android.view.ViewGroup p0, android.view.View p1, android.view.accessibility.AccessibilityEvent p2) { return false; }
        public boolean performAccessibilityAction(android.view.View p0, int p1, android.os.Bundle p2) { return false; }
        public void sendAccessibilityEvent(android.view.View p0, int p1) {}
        public void sendAccessibilityEventUnchecked(android.view.View p0, android.view.accessibility.AccessibilityEvent p1) {}
    }
    public static class BaseSavedState {
        public BaseSavedState(android.os.Parcel p0) {}
        public BaseSavedState(android.os.Parcel p0, java.lang.ClassLoader p1) {}
        public BaseSavedState(android.os.Parcelable p0) {}
        public void writeToParcel(android.os.Parcel p0, int p1) {}
    }
    public static class OnCreateContextMenuListener {
    }
    public static class OnHoverListener {
    }
    public static class OnUnhandledKeyEventListener {
    }
    public static class DragShadowBuilder {
    }
}
