package androidx.compose.runtime;

public interface SnapshotMutationPolicy<T> {
    boolean equivalent(T a, T b);

    T merge(T previous, T current, T applied);
}
