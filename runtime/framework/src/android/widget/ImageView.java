package android.widget;

import android.content.Context;
import android.graphics.ColorFilter;
import android.graphics.Matrix;
import android.graphics.PorterDuff;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.view.View;

public class ImageView extends View {
    public static final int CENTER = 5;
    public static final int CENTER_CROP = 6;
    public static final int CENTER_INSIDE = 7;
    public static final int FIT_CENTER = 6;
    public static final int FIT_XY = 0;

    public enum ScaleType {
        MATRIX(0),
        FIT_XY(1),
        FIT_START(2),
        FIT_CENTER(3),
        FIT_END(4),
        CENTER(5),
        CENTER_CROP(6),
        CENTER_INSIDE(7);

        final int nativeInt;

        private ScaleType(int ni) {
            this.nativeInt = ni;
        }
    }

    private int imageResource;
    private int scaleType = FIT_CENTER;
    private Drawable drawable;
    private Matrix imageMatrix;
    private int imageAlpha = 255;
    private boolean adjustViewBounds;

    public ImageView(Context context) {
        super(context);
    }

    public ImageView(Context context, int style) {
        super(context);
    }

    public ImageView(Context context, android.util.AttributeSet attrs) {
        super(context, attrs);
    }

    public ImageView(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }

    public void setImageResource(int resId) {
        this.imageResource = resId;
    }

    public int getImageResource() {
        return imageResource;
    }

    public void setImageBitmap(Object bitmap) {}

    public void setImageDrawable(Drawable drawable) {
        this.drawable = drawable;
    }

    public Drawable getDrawable() {
        return drawable;
    }

    public void setImageURI(Uri uri) {}

    public Uri getImageURI() {
        return null;
    }

    public void setScaleType(ScaleType scaleType) {
        this.scaleType = scaleType == null ? FIT_CENTER : scaleType.nativeInt;
    }

    public void setScaleType(int scaleType) {
        this.scaleType = scaleType;
    }

    public int getScaleType() {
        return scaleType;
    }

    public ScaleType getScaleTypeEnum() {
        if (scaleType == MATRIX_INDEX) {
            return ScaleType.MATRIX;
        }
        if (scaleType == FIT_XY) {
            return ScaleType.FIT_XY;
        }
        if (scaleType == 2) {
            return ScaleType.FIT_START;
        }
        if (scaleType == 3) {
            return ScaleType.FIT_CENTER;
        }
        if (scaleType == 4) {
            return ScaleType.FIT_END;
        }
        if (scaleType == CENTER) {
            return ScaleType.CENTER;
        }
        if (scaleType == CENTER_CROP) {
            return ScaleType.CENTER_CROP;
        }
        if (scaleType == CENTER_INSIDE) {
            return ScaleType.CENTER_INSIDE;
        }
        return ScaleType.FIT_CENTER;
    }

    private static final int MATRIX_INDEX = 0;

    public void setAdjustViewBounds(boolean adjustViewBounds) {
        this.adjustViewBounds = adjustViewBounds;
    }

    public boolean getAdjustViewBounds() {
        return adjustViewBounds;
    }

    public void setColorFilter(ColorFilter cf) {}

    public void setColorFilter(int color, PorterDuff.Mode mode) {}

    public void clearColorFilter() {}

    public void setImageMatrix(Matrix matrix) {
        this.imageMatrix = matrix;
    }

    public Matrix getImageMatrix() {
        if (imageMatrix == null) {
            imageMatrix = new Matrix();
        }
        return imageMatrix;
    }

    public void setImageAlpha(int alpha) {
        this.imageAlpha = alpha;
    }

    public int getImageAlpha() {
        return imageAlpha;
    }

    public void setAlpha(int alpha) {
        this.imageAlpha = alpha;
    }

    public void setCropToPadding(boolean cropToPadding) {}

    public void setImageLevel(int level) {}

    public void setImageState(int[] state, boolean merge) {}

    public void setSelected(boolean selected) {
        super.setSelected(selected);
    }

    public android.content.res.ColorStateList getImageTintList() { return null; }
    public android.graphics.PorterDuff.Mode getImageTintMode() { return null; }
    public boolean hasOverlappingRendering() { return false; }
    public void onAnimationEnd() {}
    public void onAnimationStart() {}
    public void onAttachedToWindow() {}
    public void onDetachedFromWindow() {}
    public void onMeasure(int p0, int p1) {}
    public void onSizeChanged(int p0, int p1, int p2, int p3) {}
    public void setColorFilter(int p0) {}
    public boolean setFrame(int p0, int p1, int p2, int p3) { return false; }
    public void setImageBitmap(android.graphics.Bitmap p0) {}
    public void setImageTintList(android.content.res.ColorStateList p0) {}
    public void setImageTintMode(android.graphics.PorterDuff.Mode p0) {}
    public void setMaxHeight(int p0) {}
    public void setMaxWidth(int p0) {}
    public void setPaddingRelative(int p0, int p1, int p2, int p3) {}
}
