package androidx.lifecycle;

import java.util.ArrayList;

public abstract class LiveData<T> {
    private final Object dataLock = new Object();
    private final ArrayList<ObserverWrapper<T>> observers = new ArrayList<ObserverWrapper<T>>();
    private T data;
    private int version = -1;

    public LiveData() {
    }

    public LiveData(T value) {
        this.data = value;
        this.version = 0;
    }

    private static final class ObserverWrapper<T> {
        final Observer<? super T> observer;
        final LifecycleOwner owner;
        int lastVersion = -1;
        boolean active;
        LifecycleObserver lifecycleObserver;

        ObserverWrapper(Observer<? super T> observer, LifecycleOwner owner) {
            this.observer = observer;
            this.owner = owner;
        }
    }

    public void observe(LifecycleOwner owner, final Observer<? super T> observer) {
        if (owner == null) {
            throw new IllegalArgumentException("owner cannot be null");
        }
        if (observer == null) {
            throw new IllegalArgumentException("observer cannot be null");
        }
        if (owner.getLifecycle().getCurrentState() == Lifecycle.State.DESTROYED) {
            return;
        }
        final ObserverWrapper<T> wrapper = new ObserverWrapper<T>(observer, owner);
        wrapper.lifecycleObserver = new LifecycleEventObserver() {
            @Override
            public void onStateChanged(LifecycleOwner source, Lifecycle.Event event) {
                Lifecycle.State state = source.getLifecycle().getCurrentState();
                if (state == Lifecycle.State.DESTROYED) {
                    removeObserver(wrapper.observer);
                    return;
                }
                boolean nowActive = state.isAtLeast(Lifecycle.State.STARTED);
                if (nowActive != wrapper.active) {
                    wrapper.active = nowActive;
                    considerNotify(wrapper);
                }
            }
        };
        observers.add(wrapper);
        owner.getLifecycle().addObserver(wrapper.lifecycleObserver);
        considerNotify(wrapper);
    }

    public void observeForever(final Observer<? super T> observer) {
        if (observer == null) {
            throw new IllegalArgumentException("observer cannot be null");
        }
        ObserverWrapper<T> wrapper = new ObserverWrapper<T>(observer, null);
        wrapper.active = true;
        observers.add(wrapper);
        considerNotify(wrapper);
    }

    public void removeObserver(final Observer<? super T> observer) {
        if (observer == null) {
            return;
        }
        for (int i = observers.size() - 1; i >= 0; i--) {
            ObserverWrapper<T> wrapper = observers.get(i);
            if (wrapper.observer == observer) {
                observers.remove(i);
                if (wrapper.owner != null && wrapper.lifecycleObserver != null) {
                    wrapper.owner.getLifecycle().removeObserver(wrapper.lifecycleObserver);
                }
            }
        }
    }

    public void removeObservers(LifecycleOwner owner) {
        if (owner == null) {
            return;
        }
        for (int i = observers.size() - 1; i >= 0; i--) {
            ObserverWrapper<T> wrapper = observers.get(i);
            if (wrapper.owner == owner) {
                observers.remove(i);
                if (wrapper.lifecycleObserver != null) {
                    owner.getLifecycle().removeObserver(wrapper.lifecycleObserver);
                }
            }
        }
    }

    protected void setValue(T value) {
        synchronized (dataLock) {
            data = value;
            version++;
        }
        ArrayList<ObserverWrapper<T>> snapshot = new ArrayList<ObserverWrapper<T>>(observers);
        for (int i = 0; i < snapshot.size(); i++) {
            considerNotify(snapshot.get(i));
        }
    }

    protected void postValue(T value) {
        setValue(value);
    }

    public T getValue() {
        return data;
    }

    public boolean hasObservers() {
        return !observers.isEmpty();
    }

    public boolean hasActiveObservers() {
        for (int i = 0; i < observers.size(); i++) {
            if (observers.get(i).active) {
                return true;
            }
        }
        return false;
    }

    protected void onActive() {
    }

    protected void onInactive() {
    }

    private void considerNotify(ObserverWrapper<T> wrapper) {
        if (!wrapper.active) {
            return;
        }
        if (wrapper.lastVersion >= version) {
            return;
        }
        wrapper.lastVersion = version;
        wrapper.observer.onChanged(data);
    }
}
