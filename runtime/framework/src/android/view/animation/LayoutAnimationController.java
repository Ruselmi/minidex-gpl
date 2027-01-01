package android.view.animation;

public class LayoutAnimationController {
    public static final int ORDER_NORMAL = 0;
    public static final int ORDER_REVERSE = 1;
    public static final int ORDER_RANDOM = 2;

    public LayoutAnimationController() {}

    public LayoutAnimationController(Animation animation) {}

    public LayoutAnimationController(Animation animation, float delay) {}

    public void setOrder(int order) {}

    public int getOrder() {
        return ORDER_NORMAL;
    }

    public void setDelay(float delay) {}

    public void setInterpolator(Interpolator interpolator) {}

    public void start() {}
}
