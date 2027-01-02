package android.widget;

import android.content.Context;

public class CompoundButton extends android.widget.Button {
    public interface OnCheckedChangeListener {
        void onCheckedChanged(CompoundButton buttonView, boolean isChecked);
    }

    private boolean checked;
    private OnCheckedChangeListener listener;

    public CompoundButton() {
        super((Context) null);
    }

    public CompoundButton(Context context) {
        super(context);
    }

    public CompoundButton(Context context, int style) {
        super(context, style);
    }

    public CompoundButton(Context context, android.util.AttributeSet attrs) {
        super(context);
    }

    public CompoundButton(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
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

    public void setOnCheckedChangeListener(OnCheckedChangeListener listener) {
        this.listener = listener;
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

    public void drawableHotspotChanged(float p0, float p1) {}
    public android.graphics.drawable.Drawable getButtonDrawable() { return null; }
    public android.content.res.ColorStateList getButtonTintList() { return null; }
    public android.graphics.PorterDuff.Mode getButtonTintMode() { return null; }
    public int[] onCreateDrawableState(int p0) { return null; }
    public void onInitializeAccessibilityEvent(android.view.accessibility.AccessibilityEvent p0) {}
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public void onLayout(boolean p0, int p1, int p2, int p3, int p4) {}
    public void onMeasure(int p0, int p1) {}
    public void onPopulateAccessibilityEvent(android.view.accessibility.AccessibilityEvent p0) {}
    public void setAllCaps(boolean p0) {}
    public void setButtonDrawable(android.graphics.drawable.Drawable p0) {}
    public void setButtonTintList(android.content.res.ColorStateList p0) {}
    public void setButtonTintMode(android.graphics.PorterDuff.Mode p0) {}
    public boolean verifyDrawable(android.graphics.drawable.Drawable p0) { return false; }
}
