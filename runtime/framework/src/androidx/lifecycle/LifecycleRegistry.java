package androidx.lifecycle;

import java.util.ArrayList;

public class LifecycleRegistry extends Lifecycle {
    private final LifecycleOwner owner;
    private final ArrayList<LifecycleObserver> observers = new ArrayList<LifecycleObserver>();
    private final ArrayList<State> observerStates = new ArrayList<State>();
    private State currentState = State.INITIALIZED;

    public LifecycleRegistry(LifecycleOwner provider) {
        this.owner = provider;
    }

    public static LifecycleRegistry createUnsafe(LifecycleOwner owner) {
        return new LifecycleRegistry(owner);
    }

    @Override
    public void addObserver(LifecycleObserver observer) {
        if (observer == null) {
            return;
        }
        if (observers.indexOf(observer) >= 0) {
            return;
        }
        observers.add(observer);
        observerStates.add(State.INITIALIZED);
        moveObserver(observers.size() - 1, currentState);
    }

    @Override
    public void removeObserver(LifecycleObserver observer) {
        int index = observers.indexOf(observer);
        if (index >= 0) {
            observers.remove(index);
            observerStates.remove(index);
        }
    }

    @Override
    public State getCurrentState() {
        return currentState;
    }

    public int getObserverCount() {
        return observers.size();
    }

    public void setCurrentState(State state) {
        if (state == null) {
            return;
        }
        currentState = state;
        for (int i = 0; i < observers.size(); i++) {
            moveObserver(i, state);
        }
    }

    public void handleLifecycleEvent(Event event) {
        if (event == null) {
            return;
        }
        State target = event.getTargetState();
        if (target == null) {
            return;
        }
        setCurrentState(target);
    }

    private void moveObserver(int index, State target) {
        State from = observerStates.get(index);
        if (from == target) {
            return;
        }
        LifecycleObserver observer = observers.get(index);
        if (target.compareTo(from) > 0) {
            State state = from;
            while (state.compareTo(target) < 0) {
                Event event = Event.upFrom(state);
                if (event == null) {
                    break;
                }
                if (event.getTargetState() != null) {
                    state = event.getTargetState();
                }
                observerStates.set(index, state);
                dispatch(observer, event);
                if (observers.indexOf(observer) != index) {
                    return;
                }
            }
        } else {
            State state = from;
            while (state.compareTo(target) > 0) {
                Event event = Event.downFrom(state);
                if (event == null) {
                    break;
                }
                if (event.getTargetState() != null) {
                    state = event.getTargetState();
                }
                observerStates.set(index, state);
                dispatch(observer, event);
                if (observers.indexOf(observer) != index) {
                    return;
                }
            }
        }
    }

    private void dispatch(LifecycleObserver observer, Event event) {
        if (observer instanceof LifecycleEventObserver) {
            ((LifecycleEventObserver) observer).onStateChanged(owner, event);
        }
    }
}
