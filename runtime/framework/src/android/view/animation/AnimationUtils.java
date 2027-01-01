package android.view.animation;

public class AnimationUtils {
    public AnimationUtils() {}

    public static long currentAnimationTimeMillis() {
        return 0L;
    }

    public static Animation loadAnimation(android.content.Context context, int id) {
        return new Animation();
    }

    public static Interpolator loadInterpolator(android.content.Context context, int id) {
        return new LinearInterpolator();
    }

    public static LayoutAnimationController loadLayoutAnimation(android.content.Context context, int id) {
        return new LayoutAnimationController();
    }

    public static void makeInAnimation(android.content.Context c, boolean isImage) {}

    public static void makeOutAnimation(android.content.Context c, boolean isImage) {}
}
