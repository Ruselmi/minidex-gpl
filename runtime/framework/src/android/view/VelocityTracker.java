package android.view;

public class VelocityTracker {
    private float velocityX;
    private float velocityY;

    private VelocityTracker() {}

    public static VelocityTracker obtain() {
        return new VelocityTracker();
    }

    public void addMovement(MotionEvent ev) {}

    public void clear() {
        velocityX = 0f;
        velocityY = 0f;
    }

    public void recycle() {}

    public void computeCurrentVelocity(int units) {
        computeCurrentVelocity(units, Float.MAX_VALUE);
    }

    public void computeCurrentVelocity(int units, float maxVelocity) {}

    public float getXVelocity() {
        return velocityX;
    }

    public float getYVelocity() {
        return velocityY;
    }

    public float getXVelocity(int id) {
        return velocityX;
    }

    public float getYVelocity(int id) {
        return velocityY;
    }
}
