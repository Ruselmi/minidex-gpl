package android.view.accessibility;

public class AccessibilityEvent {
    private int eventType;

    public AccessibilityEvent() {}

    public int getEventType() {
        return eventType;
    }

    public void setEventType(int eventType) {
        this.eventType = eventType;
    }

    public int getContentChangeTypes() { return 0; }
    public static android.view.accessibility.AccessibilityEvent obtain() { return null; }
    public static android.view.accessibility.AccessibilityEvent obtain(int p0) { return null; }
    public void setContentChangeTypes(int p0) {}
    public void setPackageName(java.lang.CharSequence p0) {}
}
