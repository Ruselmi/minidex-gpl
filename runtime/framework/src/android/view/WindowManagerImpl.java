package android.view;

public class WindowManagerImpl implements WindowManager {
    private final Display display = new Display();

    public WindowManagerImpl() {}

    public Display getDefaultDisplay() {
        return display;
    }

    public WindowMetrics getCurrentWindowMetrics() {
        return new WindowMetrics(new android.graphics.Rect(0, 0, 1080, 1920));
    }

    public WindowMetrics getMaximumWindowMetrics() {
        return getCurrentWindowMetrics();
    }
}
