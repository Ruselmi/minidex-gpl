package android.view;

import android.graphics.Rect;

public final class WindowMetrics {
    private final Rect bounds;

    public WindowMetrics(Rect bounds) {
        this.bounds = bounds != null ? bounds : new Rect(0, 0, 1080, 1920);
    }

    public Rect getBounds() {
        return new Rect(bounds);
    }
}
