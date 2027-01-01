package android.view;

public abstract class InputEvent {
    private long eventTime;

    public InputEvent() {}

    public long getEventTime() {
        return eventTime;
    }

    public long getDeviceId() {
        return -1;
    }
}
