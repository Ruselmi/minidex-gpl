package android.widget;

import android.content.Context;

public class ImageButton extends ImageView {
    public ImageButton(Context context) {
        super(context);
    }

    public ImageButton(Context context, int style) {
        super(context, style);
    }

    public boolean hasOverlappingRendering() { return false; }
    public void onAttachedToWindow() {}
    public int[] onCreateDrawableState(int p0) { return null; }
    public void onDetachedFromWindow() {}
    public void onRestoreInstanceState(android.os.Parcelable p0) {}
    public android.os.Parcelable onSaveInstanceState() { return null; }
    public void setImageBitmap(android.graphics.Bitmap p0) {}
}
