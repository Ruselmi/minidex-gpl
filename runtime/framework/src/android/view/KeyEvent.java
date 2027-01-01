package android.view;

public class KeyEvent {
    public static final int ACTION_DOWN = 0;
    public static final int ACTION_UP = 1;
    public static final int ACTION_MULTIPLE = 2;
    public static final int KEYCODE_UNKNOWN = 0;
    public static final int KEYCODE_HOME = 3;
    public static final int KEYCODE_BACK = 4;
    public static final int KEYCODE_CALL = 5;
    public static final int KEYCODE_ENDCALL = 6;
    public static final int KEYCODE_ENTER = 66;
    public static final int KEYCODE_DEL = 67;
    public static final int KEYCODE_MENU = 82;
    public static final int KEYCODE_SEARCH = 84;
    public static final int KEYCODE_VOLUME_UP = 24;
    public static final int KEYCODE_VOLUME_DOWN = 25;
    public static final int KEYCODE_POWER = 26;
    public static final int KEYCODE_DPAD_UP = 19;
    public static final int KEYCODE_DPAD_DOWN = 20;
    public static final int KEYCODE_DPAD_LEFT = 21;
    public static final int KEYCODE_DPAD_RIGHT = 22;
    public static final int KEYCODE_DPAD_CENTER = 23;
    public static final int KEYCODE_SPACE = 62;
    public static final int KEYCODE_ESCAPE = 111;
    public static final int KEYCODE_TAB = 61;
    public static final int KEYCODE_SHIFT_LEFT = 59;
    public static final int KEYCODE_SHIFT_RIGHT = 60;
    public static final int KEYCODE_ALT_LEFT = 57;
    public static final int KEYCODE_ALT_RIGHT = 58;
    public static final int KEYCODE_CTRL_LEFT = 113;
    public static final int KEYCODE_CTRL_RIGHT = 114;
    public static final int META_SHIFT_ON = 0x01;
    public static final int META_ALT_ON = 0x02;
    public static final int META_SYM_ON = 0x04;
    public static final int META_META_ON = 0x10000;
    public static final int META_CTRL_ON = 0x1000;
    public static final int META_ALT_LEFT_ON = 0x10;
    public static final int META_ALT_RIGHT_ON = 0x20;
    public static final int META_SHIFT_LEFT_ON = 0x40;
    public static final int META_SHIFT_RIGHT_ON = 0x80;
    public static final int FLAG_LONG_PRESS = 0x80;
    public static final int FLAG_CANCELED = 0x20;
    public static final int FLAG_TRACKING = 0x200;

    public interface Callback {
        boolean onKeyDown(int keyCode, KeyEvent event);

        boolean onKeyLongPress(int keyCode, KeyEvent event);

        boolean onKeyUp(int keyCode, KeyEvent event);

        boolean onKeyMultiple(int keyCode, int count, KeyEvent event);
    }

    public static class DispatcherState {
        public DispatcherState() {}

        public void reset() {}

        public void reset(Object target) {}
    
    public void handleUpEvent(android.view.KeyEvent p0) {}
    public boolean isTracking(android.view.KeyEvent p0) { return false; }
    public void startTracking(android.view.KeyEvent p0, java.lang.Object p1) {}
}

    private final int action;
    private final int keyCode;
    private final int metaState;
    private final int repeatCount;
    private final int flags;
    private final int deviceId;
    private long downTime;
    private long eventTime;

    public KeyEvent(int action, int code) {
        this(action, code, 0);
    }

    public KeyEvent(int action, int code, int metaState) {
        this.action = action;
        this.keyCode = code;
        this.metaState = metaState;
        this.repeatCount = 0;
        this.flags = 0;
        this.deviceId = -1;
    }

    public KeyEvent(long downTime, long eventTime, int action, int code, int repeat) {
        this.action = action;
        this.keyCode = code;
        this.repeatCount = repeat;
        this.metaState = 0;
        this.flags = 0;
        this.deviceId = -1;
        this.downTime = downTime;
        this.eventTime = eventTime;
    }

    public int getAction() {
        return action;
    }

    public int getKeyCode() {
        return keyCode;
    }

    public int getMetaState() {
        return metaState;
    }

    public int getRepeatCount() {
        return repeatCount;
    }

    public int getFlags() {
        return flags;
    }

    public int getDeviceId() {
        return deviceId;
    }

    public long getDownTime() {
        return downTime;
    }

    public long getEventTime() {
        return eventTime;
    }

    public boolean hasNoModifiers() {
        return (metaState & (META_SHIFT_ON | META_ALT_ON | META_META_ON | META_CTRL_ON)) == 0;
    }

    public boolean hasModifiers(int modifiers) {
        return (metaState & modifiers) == modifiers;
    }

    public boolean isShiftPressed() {
        return (metaState & META_SHIFT_ON) != 0;
    }

    public boolean isAltPressed() {
        return (metaState & META_ALT_ON) != 0;
    }

    public boolean isCtrlPressed() {
        return (metaState & META_CTRL_ON) != 0;
    }

    public boolean isCanceled() {
        return (flags & FLAG_CANCELED) != 0;
    }

    public boolean isTracking() {
        return (flags & FLAG_TRACKING) != 0;
    }

    public boolean isSystem() {
        return false;
    }

    public int getModifiers() {
        return metaState;
    }

    public boolean getKeyData(KeyCharacterMap.KeyData results) {
        return false;
    }

    public static int normalizeMetaState(int metaState) {
        return metaState;
    }

    public static boolean isModifierKey(int keyCode) {
        return keyCode == KEYCODE_SHIFT_LEFT || keyCode == KEYCODE_SHIFT_RIGHT
                || keyCode == KEYCODE_ALT_LEFT || keyCode == KEYCODE_ALT_RIGHT
                || keyCode == KEYCODE_CTRL_LEFT || keyCode == KEYCODE_CTRL_RIGHT;
    }

    public static boolean metaStateHasNoModifiers(int metaState) {
        return (metaState & (META_SHIFT_ON | META_ALT_ON | META_META_ON | META_CTRL_ON)) == 0;
    }

    public static boolean metaStateHasModifiers(int metaState, int modifiers) {
        return (metaState & modifiers) == modifiers;
    }

    public boolean dispatch(Callback receiver, DispatcherState state, Object target) {
        if (receiver == null) {
            return false;
        }
        if (action == ACTION_DOWN) {
            return receiver.onKeyDown(keyCode, this);
        }
        if (action == ACTION_UP) {
            return receiver.onKeyUp(keyCode, this);
        }
        if (action == ACTION_MULTIPLE) {
            return receiver.onKeyMultiple(keyCode, repeatCount, this);
        }
        return false;
    }

    public String toString() {
        return "KeyEvent{action=" + action + " keyCode=" + keyCode + "}";
    }
}
