package android.view.inputmethod;

public class EditorInfo {
    public static final int IME_ACTION_UNSPECIFIED = 0;
    public static final int IME_ACTION_NONE = 1;
    public static final int IME_ACTION_GO = 2;
    public static final int IME_ACTION_SEARCH = 3;
    public static final int IME_ACTION_SEND = 4;
    public static final int IME_ACTION_NEXT = 5;
    public static final int IME_ACTION_DONE = 6;
    public static final int IME_ACTION_PREVIOUS = 7;

    public static final int IME_FLAG_NO_EXTRACT_UI = 0x10000000;
    public static final int IME_FLAG_NO_ACCESSORY_ACTION = 0x20000000;
    public static final int IME_FLAG_NO_ENTER_ACTION = 0x40000000;
    public static final int IME_FLAG_NAVIGATE_NEXT = 0x08000000;
    public static final int IME_FLAG_NAVIGATE_PREVIOUS = 0x04000000;
    public static final int IME_FLAG_FORCE_ASCII = 0x80000000;

    public static final int IME_NULL = 0;
    public static final int IME_MASK_ACTION = 0x000000ff;
    public static final int IME_FLAG_NO_FULLSCREEN = 0x02000000;

    public static final int IME_ACTION_MASK = 0x000000ff;

    public int inputType;
    public int imeOptions;
    public String actionLabel;
    public int actionId;
    public CharSequence hintText;
    public CharSequence label;
    public int initialSelStart;
    public int initialSelEnd;
    public int initialCapsMode;
    public String packageName;
    public String fieldName;
    public String fieldId;
    public android.os.Bundle extras;

    public EditorInfo() {}

    public void setInitialSurroundingSubText(java.lang.CharSequence p0, int p1) {}

    public void setInitialSurroundingText(java.lang.CharSequence p0) {}
}
