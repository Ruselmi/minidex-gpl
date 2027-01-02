package android.widget;

import android.content.Context;

public class SeekBar extends ProgressBar {
    public interface OnSeekBarChangeListener {
        void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser);

        void onStartTrackingTouch(SeekBar seekBar);

        void onStopTrackingTouch(SeekBar seekBar);
    }

    private OnSeekBarChangeListener listener;
    private android.graphics.drawable.Drawable thumb;
    private int thumbOffset;
    private int keyProgressIncrement = 1;
    private int min;

    public SeekBar() {
        this(null);
    }

    public SeekBar(Context context) {
        super(context);
    }

    public SeekBar(Context context, int style) {
        super(context, style);
    }

    public SeekBar(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context);
    }

    public void setOnSeekBarChangeListener(OnSeekBarChangeListener listener) {
        this.listener = listener;
    }

    public OnSeekBarChangeListener getOnSeekBarChangeListener() {
        return listener;
    }

    @Override
    public void setProgress(int progress) {
        int max = getMax();
        if (progress < min) {
            progress = min;
        }
        if (max > min && progress > max) {
            progress = max;
        }
        super.setProgress(progress);
        if (listener != null) {
            listener.onProgressChanged(this, progress, false);
        }
    }

    @Override
    public void setProgress(int progress, boolean animate) {
        setProgress(progress);
    }

    public int getMin() {
        return min;
    }

    public void setMin(int min) {
        this.min = min;
    }

    public void onStartTrackingTouch() {
        if (listener != null) {
            listener.onStartTrackingTouch(this);
        }
    }

    public void onStopTrackingTouch() {
        if (listener != null) {
            listener.onStopTrackingTouch(this);
        }
    }

    public void setThumb(android.graphics.drawable.Drawable thumb) {
        this.thumb = thumb;
    }

    public android.graphics.drawable.Drawable getThumb() {
        return thumb;
    }

    public void setThumbOffset(int thumbOffset) {
        this.thumbOffset = thumbOffset;
    }

    public int getThumbOffset() {
        return thumbOffset;
    }

    public void setKeyProgressIncrement(int increment) {
        this.keyProgressIncrement = increment;
    }

    public int getKeyProgressIncrement() {
        return keyProgressIncrement;
    }

    public void drawableStateChanged() {}
    public void jumpDrawablesToCurrentState() {}
    public void onDraw(android.graphics.Canvas p0) {}
}
