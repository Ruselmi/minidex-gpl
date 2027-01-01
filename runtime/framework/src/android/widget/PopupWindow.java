package android.widget;

import android.content.Context;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.transition.Transition;
import android.util.AttributeSet;
import android.view.View;

public class PopupWindow {
    public interface OnDismissListener {
        void onDismiss();
    }

    public static final int INPUT_METHOD_FROM_FOCUSABLE = 0;
    public static final int INPUT_METHOD_NEEDED = 1;
    public static final int INPUT_METHOD_NOT_NEEDED = 2;

    private final Context context;
    private View contentView;
    private Drawable background;
    private OnDismissListener onDismissListener;
    private View.OnTouchListener touchInterceptor;
    private boolean showing;
    private boolean focusable;
    private boolean touchable = true;
    private boolean outsideTouchable;
    private boolean clippingEnabled = true;
    private boolean overlapAnchor;
    private int width;
    private int height;
    private int inputMethodMode;
    private int windowLayoutType;
    private int animationStyle;

    public PopupWindow(Context context) {
        this.context = context;
    }

    public PopupWindow(Context context, AttributeSet attrs) {
        this.context = context;
    }

    public PopupWindow(Context context, AttributeSet attrs, int defStyleAttr) {
        this.context = context;
    }

    public PopupWindow(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this.context = context;
    }

    public PopupWindow(View contentView) {
        this(contentView, 0, 0);
    }

    public PopupWindow(View contentView, int width, int height) {
        this(contentView, width, height, false);
    }

    public PopupWindow(View contentView, int width, int height, boolean focusable) {
        this.context = contentView != null ? contentView.getContext() : null;
        this.contentView = contentView;
        this.width = width;
        this.height = height;
        this.focusable = focusable;
    }

    public void setContentView(View contentView) {
        this.contentView = contentView;
    }

    public View getContentView() {
        return contentView;
    }

    public void setWidth(int width) {
        this.width = width;
    }

    public int getWidth() {
        return width;
    }

    public void setHeight(int height) {
        this.height = height;
    }

    public int getHeight() {
        return height;
    }

    public void setFocusable(boolean focusable) {
        this.focusable = focusable;
    }

    public boolean isFocusable() {
        return focusable;
    }

    public void setTouchable(boolean touchable) {
        this.touchable = touchable;
    }

    public boolean isTouchable() {
        return touchable;
    }

    public void setOutsideTouchable(boolean touchable) {
        this.outsideTouchable = touchable;
    }

    public boolean isOutsideTouchable() {
        return outsideTouchable;
    }

    public void setClippingEnabled(boolean enabled) {
        this.clippingEnabled = enabled;
    }

    public boolean isClippingEnabled() {
        return clippingEnabled;
    }

    public void setIsClippedToScreen(boolean isClippedToScreen) {
        this.clippingEnabled = isClippedToScreen;
    }

    public void setTouchModal(boolean touchModal) {}

    public void setOverlapAnchor(boolean overlapAnchor) {
        this.overlapAnchor = overlapAnchor;
    }

    public boolean getOverlapAnchor() {
        return overlapAnchor;
    }

    public void setInputMethodMode(int mode) {
        this.inputMethodMode = mode;
    }

    public int getInputMethodMode() {
        return inputMethodMode;
    }

    public void setAnimationStyle(int animationStyle) {
        this.animationStyle = animationStyle;
    }

    public int getAnimationStyle() {
        return animationStyle;
    }

    public void setBackgroundDrawable(Drawable background) {
        this.background = background;
    }

    public Drawable getBackground() {
        return background;
    }

    public void setOnDismissListener(OnDismissListener listener) {
        this.onDismissListener = listener;
    }

    public void setTouchInterceptor(View.OnTouchListener interceptor) {
        this.touchInterceptor = interceptor;
    }

    public void setWindowLayoutType(int layoutType) {
        this.windowLayoutType = layoutType;
    }

    public int getWindowLayoutType() {
        return windowLayoutType;
    }

    public void setEnterTransition(Transition transition) {}

    public void setExitTransition(Transition transition) {}

    public void setEpicenterBounds(Rect bounds) {}

    public boolean isShowing() {
        return showing;
    }

    public void showAtLocation(View parent, int gravity, int x, int y) {
        showing = true;
    }

    public void showAsDropDown(View anchor) {
        showAsDropDown(anchor, 0, 0);
    }

    public void showAsDropDown(View anchor, int xoff, int yoff) {
        showAsDropDown(anchor, xoff, yoff, 0);
    }

    public void showAsDropDown(View anchor, int xoff, int yoff, int gravity) {
        showing = true;
    }

    public void update(View anchor, int width, int height) {}

    public void update(View anchor, int xoff, int yoff, int width, int height) {}

    public void dismiss() {
        boolean wasShowing = showing;
        showing = false;
        if (wasShowing && onDismissListener != null) {
            onDismissListener.onDismiss();
        }
    }

    public int getMaxAvailableHeight(View anchor, int yOffset) {
        return getMaxAvailableHeight(anchor, yOffset, false);
    }

    public int getMaxAvailableHeight(View anchor, int yOffset, boolean ignoreBottomDecorations) {
        return 0;
    }
}
