package android.content;

public class ComponentName {
    private final String packageName;
    private final String className;

    public ComponentName(String pkg, String cls) {
        this.packageName = pkg;
        this.className = cls;
    }

    public ComponentName(Context pkg, String cls) {
        this(pkg != null ? pkg.getPackageName() : null, cls);
    }

    public ComponentName(Context pkg, Class<?> cls) {
        this(pkg != null ? pkg.getPackageName() : null, cls != null ? cls.getName() : null);
    }

    public String getPackageName() {
        return packageName;
    }

    public String getClassName() {
        return className;
    }

    public String flattenToString() {
        return packageName + "/" + className;
    }

    public String flattenToShortString() {
        return packageName + "/" + className;
    }

    public static ComponentName unflattenFromString(String str) {
        if (str == null) {
            return null;
        }
        int sep = str.indexOf('/');
        if (sep < 0) {
            return null;
        }
        return new ComponentName(str.substring(0, sep), str.substring(sep + 1));
    }

    @Override
    public boolean equals(Object obj) {
        if (!(obj instanceof ComponentName)) {
            return false;
        }
        ComponentName other = (ComponentName) obj;
        return eq(packageName, other.packageName) && eq(className, other.className);
    }

    private static boolean eq(String a, String b) {
        return a == null ? b == null : a.equals(b);
    }

    @Override
    public int hashCode() {
        return (packageName != null ? packageName.hashCode() : 0)
                * 31 + (className != null ? className.hashCode() : 0);
    }

    @Override
    public String toString() {
        return "ComponentInfo{" + packageName + "/" + className + "}";
    }
}
