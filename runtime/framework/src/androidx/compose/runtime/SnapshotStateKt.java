package androidx.compose.runtime;

public class SnapshotStateKt {
    private SnapshotStateKt() {
    }

    public static <T> MutableState<T> mutableStateOf(T value) {
        return new SnapshotMutableStateImpl<T>(value);
    }

    public static MutableState<Integer> mutableIntStateOf(int value) {
        return new SnapshotMutableStateImpl<Integer>(Integer.valueOf(value));
    }

    public static MutableState<Long> mutableLongStateOf(long value) {
        return new SnapshotMutableStateImpl<Long>(Long.valueOf(value));
    }

    public static MutableState<Float> mutableFloatStateOf(float value) {
        return new SnapshotMutableStateImpl<Float>(Float.valueOf(value));
    }

    public static MutableState<Double> mutableDoubleStateOf(double value) {
        return new SnapshotMutableStateImpl<Double>(Double.valueOf(value));
    }

    public static <T> State<T> mutableStateOf(T value, SnapshotMutationPolicy<T> policy) {
        return new SnapshotMutableStateImpl<T>(value);
    }

    static final class SnapshotMutableStateImpl<T> implements MutableState<T> {
        private T value;

        SnapshotMutableStateImpl(T value) {
            this.value = value;
        }

        @Override
        public T getValue() {
            return value;
        }

        @Override
        public void setValue(T value) {
            this.value = value;
        }

        @Override
        public T component1() {
            return value;
        }

        @Override
        public void component2(T value) {
            this.value = value;
        }

        @Override
        public String toString() {
            return "MutableState(value=" + value + ")";
        }
    }
}
