package android.widget;

import android.content.Context;

public class EditText extends TextView {
    public EditText(Context context) {
        super(context);
        this.editable = true;
    }

    public EditText(Context context, int style) {
        super(context, style);
        this.editable = true;
    }

    public EditText(Context context, android.util.AttributeSet attrs) {
        super(context, attrs);
        this.editable = true;
    }

    public EditText(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
        this.editable = true;
    }

    public void setInputType(int type) {
        super.setInputType(type);
    }

    public int getInputType() {
        return super.getInputType();
    }

    public void setRawInputType(int type) {
        super.setInputType(type);
    }

    public void setSingleLine() {
        super.setSingleLine();
    }

    public void setSingleLine(boolean singleLine) {
        super.setSingleLine(singleLine);
    }

    public void setSelection(int index) {
        super.setSelection(index);
    }

    public void setSelection(int start, int stop) {
        super.setSelection(start, stop);
    }

    public void getFocusedRect(android.graphics.Rect p0) {}
    public android.graphics.drawable.Drawable getTextCursorDrawable() { return null; }
    public void onAttachedToWindow() {}
    public boolean onDragEvent(android.view.DragEvent p0) { return false; }
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo p0) {}
    public boolean onTextContextMenuItem(int p0) { return false; }
    public boolean requestRectangleOnScreen(android.graphics.Rect p0) { return false; }
    public void setImeHintLocales(android.os.LocaleList p0) {}
}
