package java.lang;

public abstract class Enum<E extends Enum<E>> implements Comparable<E> {
    private final String name;
    private final int ordinal;

    protected Enum(String name, int ordinal) {
        this.name = name;
        this.ordinal = ordinal;
    }

    public final String name() {
        return name;
    }

    public final int ordinal() {
        return ordinal;
    }

    public String toString() {
        return name;
    }

    public final boolean equals(Object other) {
        return this == other;
    }

    public final int hashCode() {
        return super.hashCode();
    }

    public final int compareTo(E other) {
        if (other == null) {
            throw new NullPointerException();
        }
        int a = ordinal;
        int b = other.ordinal();
        return a < b ? -1 : (a > b ? 1 : 0);
    }

    public final Class<E> getDeclaringClass() {
        return null;
    }

    public static <T extends Enum<T>> T valueOf(Class<T> enumType, String name) {
        return null;
    }

    protected final Object clone() throws CloneNotSupportedException {
        throw new CloneNotSupportedException();
    }
}
