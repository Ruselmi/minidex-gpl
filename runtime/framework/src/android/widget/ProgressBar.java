package android.widget;

import android.content.Context;
import android.view.View;

public class ProgressBar extends View {
    private int progress;
    private int max = 100;
    private boolean indeterminate;

    public ProgressBar(Context context) {
        super(context);
    }

    public ProgressBar(Context context, int style) {
        super(context);
    }

    public void setProgress(int progress) {
        this.progress = progress;
    }

    public int getProgress() {
        return progress;
    }

    public void setMax(int max) {
        this.max = max;
    }

    public int getMax() {
        return max;
    }

    public void setIndeterminate(boolean indeterminate) {
        this.indeterminate = indeterminate;
    }

    public boolean isIndeterminate() {
        return indeterminate;
    }

    public android.graphics.drawable.Drawable getIndeterminateDrawable() { return null; }
    public android.graphics.drawable.Drawable getProgressDrawable() { return null; }
    public void onAttachedToWindow() {}
    public void onDetachedFromWindow() {}
    public void onLayout(boolean p0, int p1, int p2, int p3, int p4) {}
    public void onVisibilityChanged(android.view.View p0, int p1) {}
    public void onWindowVisibilityChanged(int p0) {}
    public void setIndeterminateDrawable(android.graphics.drawable.Drawable p0) {}
    public void setIndeterminateTintList(android.content.res.ColorStateList p0) {}
    public void setProgress(int p0, boolean p1) {}
    public void setProgressDrawable(android.graphics.drawable.Drawable p0) {}
}
