package android.widget;

import android.content.Context;

public class Switch extends CompoundButton {
    private CharSequence textOn = "ON";
    private CharSequence textOff = "OFF";
    private boolean showText = true;
    private int switchPadding;
    private int thumbResource;
    private int trackResource;

    public Switch() {
        this(null);
    }

    public Switch(Context context) {
        super(context);
        syncText();
    }

    public Switch(Context context, int style) {
        super(context, style);
        syncText();
    }

    public Switch(Context context, android.util.AttributeSet attrs) {
        super(context);
        syncText();
    }

    public Switch(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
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

    public void setShowText(boolean showText) {
        this.showText = showText;
        syncText();
    }

    public boolean getShowText() {
        return showText;
    }

    public void setSwitchPadding(int pixels) {
        this.switchPadding = pixels;
    }

    public int getSwitchPadding() {
        return switchPadding;
    }

    public void setSwitchTextAppearance(Context context, int resId) {}

    public void setThumbResource(int resId) {
        this.thumbResource = resId;
    }

    public int getThumbResource() {
        return thumbResource;
    }

    public void setThumbDrawable(android.graphics.drawable.Drawable thumb) {}

    public void setTrackResource(int resId) {
        this.trackResource = resId;
    }

    public int getTrackResource() {
        return trackResource;
    }

    public void setTrackDrawable(android.graphics.drawable.Drawable track) {}

    public void setThumbTintList(android.content.res.ColorStateList tint) {}

    public void setTrackTintList(android.content.res.ColorStateList tint) {}

    public void setSplitTrack(boolean splitTrack) {}

    public boolean getSplitTrack() {
        return false;
    }

    private void syncText() {
        if (!showText) {
            setText("");
        } else {
            CharSequence state = isChecked() ? textOn : textOff;
            setText(state != null ? state : "");
        }
    }
}
