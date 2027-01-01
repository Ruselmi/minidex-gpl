package android.animation;

public class ObjectAnimator extends Animator {
    private String propertyName;
    private float floatValue;

    public ObjectAnimator() {}

    public static ObjectAnimator ofFloat(Object target, String propertyName, float... values) {
        ObjectAnimator a = new ObjectAnimator();
        a.propertyName = propertyName;
        if (values != null && values.length > 0) {
            a.floatValue = values[values.length - 1];
        }
        return a;
    }

    public static ObjectAnimator ofInt(Object target, String propertyName, int... values) {
        ObjectAnimator a = new ObjectAnimator();
        a.propertyName = propertyName;
        return a;
    }

    public static ObjectAnimator ofObject(Object target, String propertyName,
            TypeEvaluator evaluator, Object... values) {
        return new ObjectAnimator();
    }

    public ObjectAnimator setDuration(long duration) {
        super.setDuration(duration);
        return this;
    }

    public void setValues(float... values) {}

    public String getPropertyName() {
        return propertyName;
    }

    public void addUpdateListener(ValueAnimator.AnimatorUpdateListener listener) {}

    public void removeUpdateListener(ValueAnimator.AnimatorUpdateListener listener) {}

    public void removeAllUpdateListeners() {}

    public void reverse() {}

    public interface TypeEvaluator<T> {
        T evaluate(float fraction, T startValue, T endValue);
    }

    public static android.animation.ObjectAnimator ofFloat(java.lang.Object p0, android.util.Property p1, float[] p2) { return null; }
    public static android.animation.ObjectAnimator ofObject(java.lang.Object p0, android.util.Property p1, android.animation.TypeConverter p2, android.graphics.Path p3) { return null; }
    public static android.animation.ObjectAnimator ofObject(java.lang.Object p0, android.util.Property p1, android.animation.TypeEvaluator p2, java.lang.Object[] p3) { return null; }
    public static android.animation.ObjectAnimator ofPropertyValuesHolder(java.lang.Object p0, android.animation.PropertyValuesHolder[] p1) { return null; }
    public void setAutoCancel(boolean p0) {}
    public void setFloatValues(float[] p0) {}
    public void setProperty(android.util.Property p0) {}
    public void setPropertyName(java.lang.String p0) {}
}
