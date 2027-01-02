package androidx.compose.runtime;

public interface MutableState<T> extends State<T> {
    void setValue(T value);

    T component1();

    void component2(T value);
}
