package android.graphics.drawable;

import android.content.res.ColorStateList;
import android.content.res.Resources;
import android.graphics.PorterDuff;
import android.graphics.drawable.Drawable;

public class ColorDrawable extends Drawable {
    private int color;
    private ColorStateList colorStateList;

    public ColorDrawable() {
        this.color = 0xff000000;
    }

    public ColorDrawable(int color) {
        this.color = color;
    }

    public int getColor() {
        return color;
    }

    public void setColor(int color) {
        this.color = color;
        this.colorStateList = null;
    }

    public void setColor(ColorStateList colorStateList) {
        this.colorStateList = colorStateList;
        this.color = colorStateList == null ? 0 : colorStateList.getDefaultColor();
    }

    @Override
    public void setAlpha(int alpha) {
    }

    @Override
    public void setColorFilter(android.graphics.ColorFilter colorFilter) {}

    public void setColorFilter(int color, PorterDuff.Mode mode) {}

    @Override
    public void draw(android.graphics.Canvas canvas) {}

    @Override
    public boolean isStateful() {
        return colorStateList != null && colorStateList.isStateful();
    }

    @Override
    public int getChangingConfigurations() {
        return 0;
    }
}
