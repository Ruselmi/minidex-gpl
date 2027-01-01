package android.transition;

import android.view.View;

import java.util.ArrayList;
import java.util.List;

public class Transition {
    public interface TransitionListener {
        void onTransitionStart(Transition transition);
        void onTransitionEnd(Transition transition);
        void onTransitionCancel(Transition transition);
        void onTransitionPause(Transition transition);
        void onTransitionResume(Transition transition);
    }

    public static abstract class EpicenterCallback {
        public abstract android.graphics.Rect onGetEpicenter(Transition transition);
    }

    private final List<Integer> targetIds = new ArrayList<Integer>();
    private final List<String> targetNames = new ArrayList<String>();
    private final List<Class<?>> targetTypes = new ArrayList<Class<?>>();
    private final List<View> targets = new ArrayList<View>();
    private final List<TransitionListener> listeners = new ArrayList<TransitionListener>();
    private EpicenterCallback epicenterCallback;

    public Transition() {}

    public Transition addListener(TransitionListener listener) {
        if (listener != null) {
            listeners.add(listener);
        }
        return this;
    }

    public Transition removeListener(TransitionListener listener) {
        listeners.remove(listener);
        return this;
    }

    public Transition addTarget(View target) {
        if (target != null) {
            targets.add(target);
        }
        return this;
    }

    public Transition removeTarget(View target) {
        targets.remove(target);
        return this;
    }

    public Transition addTarget(int targetId) {
        targetIds.add(targetId);
        return this;
    }

    public Transition addTarget(Class<?> targetType) {
        targetTypes.add(targetType);
        return this;
    }

    public Transition addTarget(String targetName) {
        targetNames.add(targetName);
        return this;
    }

    public Transition removeTarget(int targetId) {
        targetIds.remove(targetId);
        return this;
    }

    public Transition removeTarget(Class<?> targetType) {
        targetTypes.remove(targetType);
        return this;
    }

    public Transition removeTarget(String targetName) {
        targetNames.remove(targetName);
        return this;
    }

    public List<Integer> getTargetIds() {
        return targetIds;
    }

    public List<String> getTargetNames() {
        return targetNames;
    }

    public List<Class<?>> getTargetTypes() {
        return targetTypes;
    }

    public List<View> getTargets() {
        return targets;
    }

    public void setEpicenterCallback(EpicenterCallback epicenterCallback) {
        this.epicenterCallback = epicenterCallback;
    }

    public EpicenterCallback getEpicenterCallback() {
        return epicenterCallback;
    }

    @Override
    public Transition clone() {
        Transition copy = new Transition();
        copy.targetIds.addAll(targetIds);
        copy.targetNames.addAll(targetNames);
        copy.targetTypes.addAll(targetTypes);
        copy.targets.addAll(targets);
        copy.epicenterCallback = epicenterCallback;
        return copy;
    }

    public void setDuration(long duration) {}

    public long getDuration() {
        return 0L;
    }

    public void setStartDelay(long startDelay) {}

    public long getStartDelay() {
        return 0L;
    }

    public Transition setInterpolator(android.animation.TimeInterpolator interpolator) {
        return this;
    }
}
