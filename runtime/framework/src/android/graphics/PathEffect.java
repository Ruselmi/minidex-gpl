package android.graphics;

public class PathEffect {
    public PathEffect() {}

    public static PathEffect makeDash(float[] intervals, float phase) {
        return new PathEffect();
    }

    public static PathEffect makeCornerPathEffect(float radius) {
        return new PathEffect();
    }

    public static PathEffect makeDiscretePathEffect(float segmentLength, float deviation) {
        return new PathEffect();
    }

    public static PathEffect makeComposePathEffect(PathEffect outer, PathEffect inner) {
        return new PathEffect();
    }

    public static PathEffect makeSumPathEffect(PathEffect first, PathEffect second) {
        return new PathEffect();
    }
}
