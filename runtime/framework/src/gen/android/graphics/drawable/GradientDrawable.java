package android.graphics.drawable;

import android.content.res.ColorStateList;
import android.graphics.Canvas;

public class GradientDrawable extends Drawable {
    public static final int RECTANGLE = 0;
    public static final int OVAL = 1;
    public static final int LINE = 2;
    public static final int RING = 3;

    public static final int LINEAR_GRADIENT = 0;
    public static final int RADIAL_GRADIENT = 1;
    public static final int SWEEP_GRADIENT = 2;

    public enum Orientation {
        TOP_BOTTOM,
        TR_BL,
        RIGHT_LEFT,
        BR_TL,
        BOTTOM_TOP,
        BL_TR,
        LEFT_RIGHT,
        TL_BR
    }

    private int shape = RECTANGLE;
    private int color = 0;
    private int[] colors;
    private float cornerRadius;
    private float[] cornerRadii;
    private int strokeWidth;
    private int strokeColor;
    private int gradientType = LINEAR_GRADIENT;
    private float gradientRadius;
    private Orientation orientation = Orientation.TOP_BOTTOM;
    private int width = -1;
    private int height = -1;

    public GradientDrawable() {}

    public GradientDrawable(Orientation orientation, int[] colors) {
        if (orientation != null) {
            this.orientation = orientation;
        }
        this.colors = copy(colors);
    }

    public void setShape(int shape) {
        this.shape = shape;
    }

    public int getShape() {
        return shape;
    }

    public void setColor(int argb) {
        this.color = argb;
        this.colors = null;
    }

    public void setColor(ColorStateList colorStateList) {
        this.color = colorStateList != null ? colorStateList.getDefaultColor() : 0;
        this.colors = null;
    }

    public ColorStateList getColor() {
        return ColorStateList.valueOf(color);
    }

    public void setColors(int[] colors) {
        this.colors = copy(colors);
    }

    public int[] getColors() {
        return colors != null ? copy(colors) : null;
    }

    public void setCornerRadius(float radius) {
        this.cornerRadius = radius;
        this.cornerRadii = null;
    }

    public float getCornerRadius() {
        return cornerRadius;
    }

    public void setCornerRadii(float[] radii) {
        this.cornerRadii = radii != null ? copyFloat(radii) : null;
    }

    public float[] getCornerRadii() {
        return cornerRadii != null ? copyFloat(cornerRadii) : null;
    }

    public void setStroke(int width, int color) {
        this.strokeWidth = width;
        this.strokeColor = color;
    }

    public void setStroke(int width, ColorStateList colorStateList) {
        this.strokeWidth = width;
        this.strokeColor = colorStateList != null ? colorStateList.getDefaultColor() : 0;
    }

    public int getStrokeWidth() {
        return strokeWidth;
    }

    public void setGradientType(int gradientType) {
        this.gradientType = gradientType;
    }

    public int getGradientType() {
        return gradientType;
    }

    public void setGradientRadius(float gradientRadius) {
        this.gradientRadius = gradientRadius;
    }

    public float getGradientRadius() {
        return gradientRadius;
    }

    public void setOrientation(Orientation orientation) {
        if (orientation != null) {
            this.orientation = orientation;
        }
    }

    public Orientation getOrientation() {
        return orientation;
    }

    public void setSize(int width, int height) {
        this.width = width;
        this.height = height;
    }

    public void setGradientCenter(float x, float y) {}

    public void setUseLevel(boolean useLevel) {}

    @Override
    public int getIntrinsicWidth() {
        return width;
    }

    @Override
    public int getIntrinsicHeight() {
        return height;
    }

    @Override
    public void setAlpha(int alpha) {}

    @Override
    public void setColorFilter(android.graphics.ColorFilter colorFilter) {}

    @Override
    public void draw(Canvas canvas) {}

    @Override
    public int getOpacity() {
        return android.graphics.PixelFormat.TRANSLUCENT;
    }

    private static int[] copy(int[] source) {
        if (source == null) {
            return null;
        }
        int[] out = new int[source.length];
        for (int i = 0; i < out.length; i++) {
            out[i] = source[i];
        }
        return out;
    }

    private static float[] copyFloat(float[] source) {
        float[] out = new float[source.length];
        for (int i = 0; i < out.length; i++) {
            out[i] = source[i];
        }
        return out;
    }
}
