package android.widget;

import android.content.Context;

public class RatingBar extends ProgressBar {
    public interface OnRatingBarChangeListener {
        void onRatingChanged(RatingBar ratingBar, float rating, boolean fromUser);
    }

    private float rating;
    private int numStars = 5;
    private float stepSize = 0.5f;
    private boolean indicator;
    private OnRatingBarChangeListener listener;

    public RatingBar() {
        this(null);
    }

    public RatingBar(Context context) {
        super(context);
    }

    public RatingBar(Context context, int style) {
        super(context, style);
    }

    public RatingBar(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context);
    }

    public void setOnRatingBarChangeListener(OnRatingBarChangeListener listener) {
        this.listener = listener;
    }

    public OnRatingBarChangeListener getOnRatingBarChangeListener() {
        return listener;
    }

    public void setRating(float rating) {
        float next = rating;
        if (next < 0f) {
            next = 0f;
        }
        if (numStars > 0 && next > numStars) {
            next = numStars;
        }
        if (this.rating != next) {
            this.rating = next;
            if (listener != null) {
                listener.onRatingChanged(this, next, false);
            }
        }
    }

    public float getRating() {
        return rating;
    }

    public void setNumStars(int numStars) {
        this.numStars = numStars < 0 ? 0 : numStars;
    }

    public int getNumStars() {
        return numStars;
    }

    public void setStepSize(float stepSize) {
        this.stepSize = stepSize;
    }

    public float getStepSize() {
        return stepSize;
    }

    public void setIsIndicator(boolean indicator) {
        this.indicator = indicator;
    }

    public boolean isIndicator() {
        return indicator;
    }

    public void onMeasure(int p0, int p1) {}
}
