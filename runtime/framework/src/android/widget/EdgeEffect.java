package android.widget;

import android.content.Context;
import android.graphics.Canvas;

public class EdgeEffect {
    private boolean finished = true;

    public EdgeEffect(Context context) {}

    public EdgeEffect(Context context, android.util.AttributeSet attrs) {}

    public void setSize(int width, int height) {}

    public boolean isFinished() {
        return finished;
    }

    public void finish() {
        finished = true;
    }

    public boolean draw(Canvas canvas) {
        return false;
    }

    public void onPull(float deltaDistance) {}

    public void onPull(float deltaDistance, float displacement) {}

    public float onPullDistance(float deltaDistance, float displacement) {
        return 0f;
    }

    public void onRelease() {
        finished = true;
    }

    public void onAbsorb(int velocity) {
        finished = true;
    }

    public float getDistance() {
        return 0f;
    }
}
