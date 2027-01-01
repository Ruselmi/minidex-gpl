package android.util;

public final class JsonToken {
    public static final JsonToken BEGIN_ARRAY = new JsonToken("BEGIN_ARRAY");
    public static final JsonToken END_ARRAY = new JsonToken("END_ARRAY");
    public static final JsonToken BEGIN_OBJECT = new JsonToken("BEGIN_OBJECT");
    public static final JsonToken END_OBJECT = new JsonToken("END_OBJECT");
    public static final JsonToken NAME = new JsonToken("NAME");
    public static final JsonToken STRING = new JsonToken("STRING");
    public static final JsonToken NUMBER = new JsonToken("NUMBER");
    public static final JsonToken BOOLEAN = new JsonToken("BOOLEAN");
    public static final JsonToken NULL = new JsonToken("NULL");
    public static final JsonToken END_DOCUMENT = new JsonToken("END_DOCUMENT");

    private static final JsonToken[] ALL = new JsonToken[] {
        BEGIN_ARRAY, END_ARRAY, BEGIN_OBJECT, END_OBJECT, NAME,
        STRING, NUMBER, BOOLEAN, NULL, END_DOCUMENT
    };

    private final String name;

    private JsonToken(String name) {
        this.name = name;
    }

    public String name() {
        return name;
    }

    public int ordinal() {
        for (int i = 0; i < ALL.length; i++) {
            if (ALL[i] == this) {
                return i;
            }
        }
        return -1;
    }

    public static JsonToken[] values() {
        JsonToken[] copy = new JsonToken[ALL.length];
        for (int i = 0; i < ALL.length; i++) {
            copy[i] = ALL[i];
        }
        return copy;
    }

    public static JsonToken valueOf(String name) {
        for (int i = 0; i < ALL.length; i++) {
            if (ALL[i].name.equals(name)) {
                return ALL[i];
            }
        }
        return null;
    }

    public String toString() {
        return name;
    }
}
