package android.widget;

import android.content.Context;
import android.view.View;

public class Spinner extends AdapterView {
    private CharSequence prompt;
    private android.graphics.drawable.Drawable popupBackground;
    private int dropDownWidth;
    private int dropDownHorizontalOffset;
    private int dropDownVerticalOffset;
    private int gravity;

    public Spinner() {
        this((Context) null);
    }

    public Spinner(Context context) {
        super(context);
    }

    public Spinner(Context context, int style) {
        super(context);
    }

    public Spinner(Context context, android.util.AttributeSet attrs) {
        super(context);
    }

    public Spinner(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context);
    }

    public void setAdapter(SpinnerAdapter adapter) {
        super.setAdapter((Adapter) adapter);
        if (adapter != null && adapter.getCount() > 0) {
            setSelection(0);
        } else {
            fireSelection(-1);
        }
    }

    public void setAdapter(Adapter adapter) {
        if (adapter instanceof SpinnerAdapter) {
            setAdapter((SpinnerAdapter) adapter);
        } else {
            super.setAdapter(adapter);
        }
    }

    public SpinnerAdapter getAdapter() {
        Adapter adapter = super.getAdapter();
        if (adapter instanceof SpinnerAdapter) {
            return (SpinnerAdapter) adapter;
        }
        return null;
    }

    public Object getSelectedItem() {
        Adapter adapter = super.getAdapter();
        int position = getSelectedItemPosition();
        if (adapter == null || position < 0 || position >= adapter.getCount()) {
            return null;
        }
        return adapter.getItem(position);
    }

    public long getSelectedItemId() {
        Adapter adapter = super.getAdapter();
        int position = getSelectedItemPosition();
        if (adapter == null || position < 0 || position >= adapter.getCount()) {
            return -1L;
        }
        return adapter.getItemId(position);
    }

    public void setSelection(int position) {
        setSelection(position, false);
    }

    public void setSelection(int position, boolean animate) {
        super.setSelection(position);
        fireSelection(position);
    }

    private void fireSelection(int position) {
        AdapterView.OnItemSelectedListener listener = getOnItemSelectedListener();
        if (listener == null) {
            return;
        }
        if (position >= 0) {
            listener.onItemSelected(this, null, position, getSelectedItemId());
        } else {
            listener.onNothingSelected(this);
        }
    }

    public boolean performClick() {
        return super.performClick();
    }

    public View getSelectedView() {
        return null;
    }

    public void setPrompt(CharSequence prompt) {
        this.prompt = prompt;
    }

    public CharSequence getPrompt() {
        return prompt;
    }

    public void setPopupBackgroundDrawable(android.graphics.drawable.Drawable background) {
        this.popupBackground = background;
    }

    public android.graphics.drawable.Drawable getPopupBackground() {
        return popupBackground;
    }

    public void setDropDownWidth(int pixels) {
        this.dropDownWidth = pixels;
    }

    public int getDropDownWidth() {
        return dropDownWidth;
    }

    public void setDropDownHorizontalOffset(int pixels) {
        this.dropDownHorizontalOffset = pixels;
    }

    public int getDropDownHorizontalOffset() {
        return dropDownHorizontalOffset;
    }

    public void setDropDownVerticalOffset(int pixels) {
        this.dropDownVerticalOffset = pixels;
    }

    public int getDropDownVerticalOffset() {
        return dropDownVerticalOffset;
    }

    public void setGravity(int gravity) {
        this.gravity = gravity;
    }

    public int getGravity() {
        return gravity;
    }

    public void drawableStateChanged() {}
    public void onDetachedFromWindow() {}
    public void onMeasure(int p0, int p1) {}
    public void onRestoreInstanceState(android.os.Parcelable p0) {}
    public android.os.Parcelable onSaveInstanceState() { return null; }
    public boolean onTouchEvent(android.view.MotionEvent p0) { return false; }
    public void setBackgroundDrawable(android.graphics.drawable.Drawable p0) {}
    public void setBackgroundResource(int p0) {}
}
