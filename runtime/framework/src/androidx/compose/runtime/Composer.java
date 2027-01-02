package androidx.compose.runtime;

public interface Composer {
    boolean getSkipping();

    void skipToGroupEnd();

    int changed(Object value);

    int changed(int value);

    int changed(long value);

    int changed(float value);

    int changed(boolean value);

    void startReplaceableGroup(int key);

    void startMovableGroup(int key, Object data);

    void endReplaceableGroup();

    void endMovableGroup();

    void startRestartGroup(int key);

    void endRestartGroup();
}
