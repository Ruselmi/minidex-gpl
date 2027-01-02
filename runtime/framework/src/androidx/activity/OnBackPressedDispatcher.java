package androidx.activity;

import androidx.lifecycle.Lifecycle;
import androidx.lifecycle.LifecycleEventObserver;
import androidx.lifecycle.LifecycleOwner;
import java.util.ArrayList;

public class OnBackPressedDispatcher {
    private final Runnable fallbackOnBackPressed;
    private final ArrayList<OnBackPressedCallback> callbacks = new ArrayList<OnBackPressedCallback>();

    public OnBackPressedDispatcher() {
        this(null);
    }

    public OnBackPressedDispatcher(Runnable fallbackOnBackPressed) {
        this.fallbackOnBackPressed = fallbackOnBackPressed;
    }

    public void addCallback(OnBackPressedCallback onBackPressedCallback) {
        if (onBackPressedCallback != null && !callbacks.contains(onBackPressedCallback)) {
            callbacks.add(onBackPressedCallback);
        }
    }

    public void addCallback(LifecycleOwner owner, final OnBackPressedCallback onBackPressedCallback) {
        if (owner == null || onBackPressedCallback == null) {
            return;
        }
        final Lifecycle lifecycle = owner.getLifecycle();
        lifecycle.addObserver(new LifecycleEventObserver() {
            @Override
            public void onStateChanged(LifecycleOwner source, Lifecycle.Event event) {
                if (event == Lifecycle.Event.ON_START) {
                    addCallback(onBackPressedCallback);
                } else if (event == Lifecycle.Event.ON_DESTROY) {
                    removeCallback(onBackPressedCallback);
                    source.getLifecycle().removeObserver(this);
                }
            }
        });
    }

    public void removeCallback(OnBackPressedCallback onBackPressedCallback) {
        callbacks.remove(onBackPressedCallback);
    }

    public boolean hasEnabledCallbacks() {
        for (int i = callbacks.size() - 1; i >= 0; i--) {
            if (callbacks.get(i).isEnabled()) {
                return true;
            }
        }
        return false;
    }

    public void onBackPressed() {
        for (int i = callbacks.size() - 1; i >= 0; i--) {
            OnBackPressedCallback callback = callbacks.get(i);
            if (callback.isEnabled()) {
                callback.handleOnBackPressed();
                return;
            }
        }
        if (fallbackOnBackPressed != null) {
            fallbackOnBackPressed.run();
        }
    }
}
