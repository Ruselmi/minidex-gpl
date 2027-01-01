package android.view;

import java.util.ArrayList;

public class ViewTreeObserver {
    public interface OnGlobalLayoutListener {
        void onGlobalLayout();
    }

    public interface OnScrollChangedListener {
        void onScrollChanged();
    }

    public interface OnDrawListener {
        void onDraw();
    }

    public interface OnPreDrawListener {
        boolean onPreDraw();
    }

    private final ArrayList<OnGlobalLayoutListener> globalLayoutListeners =
            new ArrayList<OnGlobalLayoutListener>();
    private final ArrayList<OnScrollChangedListener> scrollChangedListeners =
            new ArrayList<OnScrollChangedListener>();
    private final ArrayList<OnDrawListener> drawListeners = new ArrayList<OnDrawListener>();
    private final ArrayList<OnPreDrawListener> preDrawListeners =
            new ArrayList<OnPreDrawListener>();

    public ViewTreeObserver() {}

    public boolean isAlive() {
        return true;
    }

    public void addOnGlobalLayoutListener(OnGlobalLayoutListener listener) {
        if (listener != null) {
            globalLayoutListeners.add(listener);
        }
    }

    public void removeGlobalOnLayoutListener(OnGlobalLayoutListener victim) {
        globalLayoutListeners.remove(victim);
    }

    public void removeOnGlobalLayoutListener(OnGlobalLayoutListener victim) {
        globalLayoutListeners.remove(victim);
    }

    public void addOnScrollChangedListener(OnScrollChangedListener listener) {
        if (listener != null) {
            scrollChangedListeners.add(listener);
        }
    }

    public void removeOnScrollChangedListener(OnScrollChangedListener victim) {
        scrollChangedListeners.remove(victim);
    }

    public void addOnDrawListener(OnDrawListener listener) {
        if (listener != null) {
            drawListeners.add(listener);
        }
    }

    public void removeOnDrawListener(OnDrawListener victim) {
        drawListeners.remove(victim);
    }

    public void addOnPreDrawListener(OnPreDrawListener listener) {
        if (listener != null) {
            preDrawListeners.add(listener);
        }
    }

    public void removeOnPreDrawListener(OnPreDrawListener victim) {
        preDrawListeners.remove(victim);
    }

    public int getGlobalLayoutListenerCount() {
        return globalLayoutListeners.size();
    }

    public int getScrollChangedListenerCount() {
        return scrollChangedListeners.size();
    }

    public int getDrawListenerCount() {
        return drawListeners.size();
    }

    public int getPreDrawListenerCount() {
        return preDrawListeners.size();
    }

    public void dispatchOnGlobalLayout() {
        for (int i = 0; i < globalLayoutListeners.size(); i++) {
            globalLayoutListeners.get(i).onGlobalLayout();
        }
    }

    public void dispatchOnScrollChanged() {
        for (int i = 0; i < scrollChangedListeners.size(); i++) {
            scrollChangedListeners.get(i).onScrollChanged();
        }
    }

    public boolean dispatchOnPreDraw() {
        boolean proceed = true;
        for (int i = 0; i < preDrawListeners.size(); i++) {
            if (!preDrawListeners.get(i).onPreDraw()) {
                proceed = false;
            }
        }
        return proceed;
    }

    public void dispatchOnDraw() {
        for (int i = 0; i < drawListeners.size(); i++) {
            drawListeners.get(i).onDraw();
        }
    }
}
