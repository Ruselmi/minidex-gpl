package android.widget;

import android.content.Context;

public class ToggleButton extends CompoundButton {
    private CharSequence textOn = "ON";
    private CharSequence textOff = "OFF";

    public ToggleButton() {
        this(null);
    }

    public ToggleButton(Context context) {
        super(context);
        syncText();
    }

    public ToggleButton(Context context, int style) {
        super(context, style);
        syncText();
    }

    public ToggleButton(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context);
        syncText();
    }

    public void setTextOn(CharSequence textOn) {
        this.textOn = textOn;
        syncText();
    }

    public void setTextOff(CharSequence textOff) {
        this.textOff = textOff;
        syncText();
    }

    public CharSequence getTextOn() {
        return textOn;
    }

    public CharSequence getTextOff() {
        return textOff;
    }

    public void setChecked(boolean checked) {
        super.setChecked(checked);
        syncText();
    }

    public void toggle() {
        setChecked(!isChecked());
    }

    private void syncText() {
        CharSequence state = isChecked() ? textOn : textOff;
        setText(state != null ? state : "");
    }
}
