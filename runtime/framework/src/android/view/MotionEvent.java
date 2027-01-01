package android.view;

public class MotionEvent {
    public static final int ACTION_MASK = 0xff;
    public static final int ACTION_DOWN = 0;
    public static final int ACTION_UP = 1;
    public static final int ACTION_MOVE = 2;
    public static final int ACTION_CANCEL = 3;
    public static final int ACTION_OUTSIDE = 4;
    public static final int ACTION_POINTER_DOWN = 5;
    public static final int ACTION_POINTER_UP = 6;
    public static final int ACTION_HOVER_MOVE = 7;
    public static final int ACTION_SCROLL = 8;
    public static final int ACTION_HOVER_ENTER = 9;
    public static final int ACTION_HOVER_EXIT = 10;
    public static final int ACTION_POINTER_INDEX_MASK = 0xff00;
    public static final int ACTION_POINTER_INDEX_SHIFT = 8;

    public static final int AXIS_X = 0;
    public static final int AXIS_Y = 1;
    public static final int AXIS_PRESSURE = 2;
    public static final int AXIS_SIZE = 3;

    private long downTime;
    private long eventTime;
    private int action;
    private int pointerCount = 1;
    private float[] xs = new float[8];
    private float[] ys = new float[8];
    private int[] pointerIds = new int[8];
    private float xPrecision;
    private float yPrecision;
    private int metaState;
    private int source;
    private int flags;
    private int edgeFlags;
    private int deviceId;
    private float pressure = 1.0f;
    private float size = 1.0f;

    public MotionEvent() {}

    public static MotionEvent obtain(long downTime, long eventTime, int action, float x, float y, int metaState) {
        MotionEvent ev = new MotionEvent();
        ev.downTime = downTime;
        ev.eventTime = eventTime;
        ev.action = action;
        ev.xs[0] = x;
        ev.ys[0] = y;
        ev.pointerCount = 1;
        ev.metaState = metaState;
        return ev;
    }

    public static MotionEvent obtain(long downTime, long eventTime, int action, float x, float y,
            float pressure, float size, int metaState, float xPrecision, float yPrecision,
            int deviceId, int edgeFlags) {
        MotionEvent ev = obtain(downTime, eventTime, action, x, y, metaState);
        ev.pressure = pressure;
        ev.size = size;
        ev.xPrecision = xPrecision;
        ev.yPrecision = yPrecision;
        ev.deviceId = deviceId;
        ev.edgeFlags = edgeFlags;
        return ev;
    }

    public static MotionEvent obtain(MotionEvent other) {
        if (other == null) {
            return null;
        }
        MotionEvent ev = new MotionEvent();
        ev.downTime = other.downTime;
        ev.eventTime = other.eventTime;
        ev.action = other.action;
        ev.pointerCount = other.pointerCount;
        for (int i = 0; i < other.pointerCount; i++) {
            ev.xs[i] = other.xs[i];
            ev.ys[i] = other.ys[i];
            ev.pointerIds[i] = other.pointerIds[i];
        }
        ev.xPrecision = other.xPrecision;
        ev.yPrecision = other.yPrecision;
        ev.metaState = other.metaState;
        ev.source = other.source;
        ev.flags = other.flags;
        ev.edgeFlags = other.edgeFlags;
        ev.deviceId = other.deviceId;
        ev.pressure = other.pressure;
        ev.size = other.size;
        return ev;
    }

    public static MotionEvent obtainNoHistory(MotionEvent other) {
        return obtain(other);
    }

    public void recycle() {}

    public void setAction(int action) {
        this.action = action;
    }

    public int getAction() {
        return action;
    }

    public int getActionMasked() {
        return action & ACTION_MASK;
    }

    public int getActionIndex() {
        return (action & ACTION_POINTER_INDEX_MASK) >> ACTION_POINTER_INDEX_SHIFT;
    }

    public long getDownTime() {
        return downTime;
    }

    public void setDownTime(long downTime) {
        this.downTime = downTime;
    }

    public long getEventTime() {
        return eventTime;
    }

    public float getX() {
        return getX(0);
    }

    public float getY() {
        return getY(0);
    }

    public float getX(int pointerIndex) {
        if (pointerIndex < 0 || pointerIndex >= pointerCount) {
            return 0f;
        }
        return xs[pointerIndex];
    }

    public float getY(int pointerIndex) {
        if (pointerIndex < 0 || pointerIndex >= pointerCount) {
            return 0f;
        }
        return ys[pointerIndex];
    }

    public float getRawX() {
        return getX(0);
    }

    public float getRawY() {
        return getY(0);
    }

    public int getPointerCount() {
        return pointerCount;
    }

    public int getPointerId(int pointerIndex) {
        if (pointerIndex < 0 || pointerIndex >= pointerCount) {
            return -1;
        }
        return pointerIds[pointerIndex];
    }

    public int findPointerIndex(int pointerId) {
        for (int i = 0; i < pointerCount; i++) {
            if (pointerIds[i] == pointerId) {
                return i;
            }
        }
        return -1;
    }

    public int getHistorySize() {
        return 0;
    }

    public float getHistoricalX(int pointerIndex, int pos) {
        return getX(pointerIndex);
    }

    public float getHistoricalY(int pointerIndex, int pos) {
        return getY(pointerIndex);
    }

    public long getHistoricalEventTime(int pos) {
        return eventTime;
    }

    public float getTouchMajor(int pointerIndex) {
        return 0f;
    }

    public float getTouchMinor(int pointerIndex) {
        return 0f;
    }

    public float getToolMajor(int pointerIndex) {
        return 0f;
    }

    public float getToolMinor(int pointerIndex) {
        return 0f;
    }

    public float getOrientation() {
        return 0f;
    }

    public int getToolType(int pointerIndex) {
        return 0;
    }

    public int getButtonState() {
        return 0;
    }

    public int getActionButton() {
        return 0;
    }

    public long getEventTimeNanos() {
        return eventTime * 1000000L;
    }

    public float getRawX(int pointerIndex) {
        return getRawX();
    }

    public float getRawY(int pointerIndex) {
        return getRawY();
    }

    public int getMetaState() {
        return metaState;
    }

    public float getXPrecision() {
        return xPrecision;
    }

    public float getYPrecision() {
        return yPrecision;
    }

    public int getSource() {
        return source;
    }

    public int getFlags() {
        return flags;
    }

    public int getEdgeFlags() {
        return edgeFlags;
    }

    public int getDeviceId() {
        return deviceId;
    }

    public float getPressure() {
        return getPressure(0);
    }

    public float getPressure(int pointerIndex) {
        return pressure;
    }

    public float getSize() {
        return size;
    }

    public float getAxisValue(int axis) {
        if (axis == AXIS_X) {
            return getX(0);
        }
        if (axis == AXIS_Y) {
            return getY(0);
        }
        if (axis == AXIS_PRESSURE) {
            return pressure;
        }
        if (axis == AXIS_SIZE) {
            return size;
        }
        return 0f;
    }

    public MotionEvent split(int idBits) {
        return obtain(this);
    }

    public String toString() {
        return "MotionEvent{action=" + action + ", x=" + getX() + ", y=" + getY() + "}";
    }

    public void offsetLocation(float p0, float p1) {}
    public void setLocation(float p0, float p1) {}
}
