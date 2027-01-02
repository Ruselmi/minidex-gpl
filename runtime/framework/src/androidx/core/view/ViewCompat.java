package androidx.core.view;

import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.view.View;

public class ViewCompat {
    public static final int LAYOUT_DIRECTION_LTR = 0;
    public static final int LAYOUT_DIRECTION_RTL = 1;

    protected ViewCompat() {
    }

    public static void setOnApplyWindowInsetsListener(final View v, final OnApplyWindowInsetsListener listener) {
        if (listener == null) {
            v.setOnApplyWindowInsetsListener(null);
            return;
        }
        v.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            public android.view.WindowInsets onApplyWindowInsets(View view, android.view.WindowInsets insets) {
                WindowInsetsCompat result = listener.onApplyWindowInsets(view, WindowInsetsCompat.toWindowInsetsCompat(insets));
                return result == null ? null : result.toWindowInsets();
            }
        });
    }

    public static void requestApplyInsets(View v) {
        v.requestApplyInsets();
    }

    public static void setPadding(View v, int left, int top, int right, int bottom) {
        v.setPadding(left, top, right, bottom);
    }

    public static void setPaddingRelative(View v, int start, int top, int end, int bottom) {
        v.setPaddingRelative(start, top, end, bottom);
    }

    public static void setElevation(View v, float elevation) {
        v.setElevation(elevation);
    }

    public static float getElevation(View v) {
        return v.getElevation();
    }

    public static void setAlpha(View v, float alpha) {
        v.setAlpha(alpha);
    }

    public static float getAlpha(View v) {
        return v.getAlpha();
    }

    public static void setBackground(View v, Drawable background) {
        v.setBackground(background);
    }

    public static void setBackgroundColor(View v, int color) {
        v.setBackgroundColor(color);
    }

    public static void setBackgroundTintList(View v, ColorStateList tint) {
        v.setBackgroundTintList(tint);
    }

    public static ColorStateList getBackgroundTintList(View v) {
        return v.getBackgroundTintList();
    }

    public static int getLayoutDirection(View v) {
        return v.getLayoutDirection();
    }

    public static void setLayoutDirection(View v, int layoutDirection) {
        v.setLayoutDirection(layoutDirection);
    }

    public static int getPaddingStart(View v) {
        return v.getPaddingStart();
    }

    public static int getPaddingEnd(View v) {
        return v.getPaddingEnd();
    }

    public static int getMinimumWidth(View v) {
        return v.getMinimumWidth();
    }

    public static int getMinimumHeight(View v) {
        return v.getMinimumHeight();
    }

    public static void setMinimumWidth(View v, int minWidth) {
        v.setMinimumWidth(minWidth);
    }

    public static void setMinimumHeight(View v, int minHeight) {
        v.setMinimumHeight(minHeight);
    }

    public static boolean isAttachedToWindow(View v) {
        return v.isAttachedToWindow();
    }

    public static boolean isLaidOut(View v) {
        return v.getWidth() > 0 && v.getHeight() > 0;
    }

    public static void postOnAnimation(View v, Runnable action) {
        v.post(action);
    }

    public static void postInvalidateOnAnimation(View v) {
        v.postInvalidateOnAnimation();
    }

    public static void setImportantForAccessibility(View v, int mode) {
        v.setImportantForAccessibility(mode);
    }

    public static int getImportantForAccessibility(View v) {
        return v.getImportantForAccessibility();
    }

    public static void setSystemUiVisibility(View v, int visibility) {
        v.setSystemUiVisibility(visibility);
    }

    public static int getSystemUiVisibility(View v) {
        return v.getSystemUiVisibility();
    }

    public static WindowInsetsCompat getRootWindowInsets(View v) {
        return WindowInsetsCompat.toWindowInsetsCompat(v.getRootWindowInsets());
    }

    public static void setAccessibilityDelegate(View v, View.AccessibilityDelegate delegate) {
        v.setAccessibilityDelegate(delegate);
    }

    public static void setTransitionName(View v, String transitionName) {
        v.setTransitionName(transitionName);
    }

    public static boolean hasOverlappingRendering(View v) {
        return true;
    }
}
