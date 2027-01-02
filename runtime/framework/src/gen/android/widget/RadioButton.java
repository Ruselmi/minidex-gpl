package android.widget;

import android.content.Context;

public class RadioButton extends CompoundButton {
    public RadioButton() {
        this(null);
    }

    public RadioButton(Context context) {
        super(context);
    }

    public RadioButton(Context context, int style) {
        super(context, style);
    }

    public RadioButton(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context);
    }

    public void toggle() {}

    public void setChecked(boolean checked) {
        if (isChecked() == checked) {
            return;
        }
        super.setChecked(checked);
        if (checked) {
            Object parent = getParent();
            if (parent instanceof RadioGroup) {
                ((RadioGroup) parent).onRadioButtonChecked(this);
            }
        }
    }

    public boolean performClick() {
        boolean handled = super.performClick();
        if (!isChecked()) {
            setChecked(true);
        }
        return handled;
    }
}
