package android.view;

public class KeyCharacterMap {
    public static class KeyData {
        public static final int META_LENGTH = 4;
        public char displayLabel;
        public char number;
        public char[] meta = new char[META_LENGTH];

        public KeyData() {}
    }

    private KeyCharacterMap() {}

    public static KeyCharacterMap load(int deviceId) {
        return new KeyCharacterMap();
    }

    public int getKeyboardType() { return 0; }
}
