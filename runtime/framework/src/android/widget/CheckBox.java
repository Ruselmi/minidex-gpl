package android.widget;

import android.content.Context;

public class CheckBox extends Button {
    public interface OnCheckedChangeListener {
        void onCheckedChanged(CheckBox checkBox, boolean isChecked);
    }

    private boolean checked;
    private OnCheckedChangeListener listener;

    public CheckBox(Context context) {
        super(context);
    }

    public CheckBox(Context context, int style) {
        super(context, style);
    }

    public CheckBox(Context context, android.util.AttributeSet attrs) {
        super(context);
    }

    public CheckBox(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context);
    }

    public void setChecked(boolean checked) {
        if (this.checked != checked) {
            this.checked = checked;
            if (listener != null) {
                listener.onCheckedChanged(this, checked);
            }
        }
    }

    public boolean isChecked() {
        return checked;
    }

    public void toggle() {
        setChecked(!checked);
    }

    public boolean performClick() {
        boolean before = checked;
        boolean handled = super.performClick();
        if (checked == before) {
            toggle();
        }
        return handled;
    }

    public void setOnCheckedChangeListener(OnCheckedChangeListener listener) {
        this.listener = listener;
    }

    public boolean dispatchHoverEvent(android.view.MotionEvent p0) { return false; }
    public boolean dispatchKeyEvent(android.view.KeyEvent p0) { return false; }
    public android.content.res.ColorStateList getButtonTintList() { return null; }
    public void getFocusedRect(android.graphics.Rect p0) {}
    public void onAttachedToWindow() {}
    public int[] onCreateDrawableState(int p0) { return null; }
    public void onFocusChanged(boolean p0, int p1, android.graphics.Rect p2) {}
    public boolean onHoverEvent(android.view.MotionEvent p0) { return false; }
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public void onRestoreInstanceState(android.os.Parcelable p0) {}
    public void onRtlPropertiesChanged(int p0) {}
    public android.os.Parcelable onSaveInstanceState() { return null; }
    public void setAllCaps(boolean p0) {}
    public void setButtonDrawable(android.graphics.drawable.Drawable p0) {}
    public void setLines(int p0) {}
    public void setOnCheckedChangeListener(android.widget.CompoundButton.OnCheckedChangeListener p0) {}
    public void setStateDescription(java.lang.CharSequence p0) {}
    public void setText(java.lang.CharSequence p0, android.widget.TextView.BufferType p1) {}
}
