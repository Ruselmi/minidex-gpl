package android.widget;

import android.content.Context;

public class AutoCompleteTextView extends EditText {
    private boolean thresholdSet;
    private int threshold = 2;

    public AutoCompleteTextView(Context context) {
        super(context);
    }

    public void setAdapter(ListAdapter adapter) {}

    public <T extends ListAdapter> T getAdapter() {
        return null;
    }

    public void setThreshold(int threshold) {
        this.threshold = threshold;
        this.thresholdSet = true;
    }

    public int getThreshold() {
        return threshold;
    }

    public void setDropDownHeight(int height) {}

    public void setDropDownAnchor(int anchor) {}

    public void setTextDropDownEnabled(boolean enabled) {}

    public void showDropDown() {}

    public void dismissDropDown() {}

    public void setCompletionHint(CharSequence hint) {}

    public void clearListSelection() {}
    public java.lang.CharSequence convertSelectionToString(java.lang.Object p0) { return null; }
    public boolean enoughToFilter() { return false; }
    public int getDropDownAnchor() { return 0; }
    public android.graphics.drawable.Drawable getDropDownBackground() { return null; }
    public int getListSelection() { return 0; }
    public android.widget.AdapterView.OnItemClickListener getOnItemClickListener() { return null; }
    public android.widget.AdapterView.OnItemSelectedListener getOnItemSelectedListener() { return null; }
    public boolean isPopupShowing() { return false; }
    public void onAttachedToWindow() {}
    public void onDetachedFromWindow() {}
    public void onFinishInflate() {}
    public void onFocusChanged(boolean p0, int p1, android.graphics.Rect p2) {}
    public boolean onKeyPreIme(int p0, android.view.KeyEvent p1) { return false; }
    public void onMeasure(int p0, int p1) {}
    public void onWindowFocusChanged(boolean p0) {}
    public void refreshAutoCompleteResults() {}
    public void setDropDownBackgroundDrawable(android.graphics.drawable.Drawable p0) {}
    public void setDropDownHorizontalOffset(int p0) {}
    public void setDropDownWidth(int p0) {}
    public void setInputMethodMode(int p0) {}
    public void setListSelection(int p0) {}
    public void setOnDismissListener(android.widget.AutoCompleteTextView.OnDismissListener p0) {}
    public void setOnItemClickListener(android.widget.AdapterView.OnItemClickListener p0) {}
    public void setOnItemSelectedListener(android.widget.AdapterView.OnItemSelectedListener p0) {}
    public void setRawInputType(int p0) {}
    public void setText(java.lang.CharSequence p0, boolean p1) {}
    public static class OnDismissListener {
    }
}
