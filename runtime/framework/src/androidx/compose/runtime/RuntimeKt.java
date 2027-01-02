package androidx.compose.runtime;

import java.util.function.Supplier;

public class RuntimeKt {
    private RuntimeKt() {
    }

    public static <T> MutableState<T> mutableStateOf(T value) {
        return SnapshotStateKt.mutableStateOf(value);
    }

    public static <T> T remember(Composer composer, Supplier<T> calculation) {
        return ComposerKt.remember(composer, calculation);
    }

    public static <T> T remember(T value) {
        return value;
    }
}
