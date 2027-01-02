package androidx.compose.runtime;

import java.util.function.Supplier;

public class ComposerKt {
    private ComposerKt() {
    }

    public static <T> T remember(Composer composer, Supplier<T> calculation) {
        return calculation == null ? null : calculation.get();
    }

    public static <T> T remember(Composer composer, Object key, Supplier<T> calculation) {
        return calculation == null ? null : calculation.get();
    }

    public static <T> T remember(Composer composer, Object key1, Object key2, Supplier<T> calculation) {
        return calculation == null ? null : calculation.get();
    }

    public static <T> T remember(T value) {
        return value;
    }

    public static <T> T remember(Object key, T value) {
        return value;
    }
}
