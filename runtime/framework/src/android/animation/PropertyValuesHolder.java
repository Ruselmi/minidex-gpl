package android.animation;

public class PropertyValuesHolder {
    private PropertyValuesHolder() {}

    public static PropertyValuesHolder ofFloat(String propertyName, float... values) {
        return new PropertyValuesHolder();
    }

    public static PropertyValuesHolder ofInt(String propertyName, int... values) {
        return new PropertyValuesHolder();
    }

    public static PropertyValuesHolder ofObject(String propertyName,
            ObjectAnimator.TypeEvaluator evaluator, Object... values) {
        return new PropertyValuesHolder();
    }

    public android.animation.PropertyValuesHolder clone() { return null; }
    public static android.animation.PropertyValuesHolder ofKeyframe(java.lang.String p0, android.animation.Keyframe[] p1) { return null; }
    public static android.animation.PropertyValuesHolder ofObject(java.lang.String p0, android.animation.TypeEvaluator p1, java.lang.Object[] p2) { return null; }
    public void setEvaluator(android.animation.TypeEvaluator p0) {}
    public void setFloatValues(float[] p0) {}
}
