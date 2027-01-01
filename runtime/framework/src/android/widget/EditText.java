package android.widget;

import android.content.Context;

public class EditText extends TextView {
    private String hint = "";
    private int inputType;

    public EditText(Context context) {
        super(context);
    }

    public EditText(Context context, int style) {
        super(context, style);
    }

    public void setHint(CharSequence hint) {
        this.hint = hint == null ? "" : hint.toString();
    }

    public CharSequence getHint() {
        return hint;
    }

    public void setInputType(int type) {
        this.inputType = type;
    }

    public int getInputType() {
        return inputType;
    }

    public void setSingleLine() {}

    public void setSingleLine(boolean singleLine) {}

    public void getFocusedRect(android.graphics.Rect p0) {}
    public android.graphics.drawable.Drawable getTextCursorDrawable() { return null; }
    public void onAttachedToWindow() {}
    public boolean onDragEvent(android.view.DragEvent p0) { return false; }
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public boolean onTextContextMenuItem(int p0) { return false; }
    public boolean requestRectangleOnScreen(android.graphics.Rect p0) { return false; }
    public void setImeHintLocales(android.os.LocaleList p0) {}
    public void setRawInputType(int p0) {}
    public void setSelection(int p0) {}
}
