package androidx.lifecycle;

import java.util.HashMap;
import java.util.Map;

public class ViewModelStore {
    private final HashMap<String, ViewModel> map = new HashMap<String, ViewModel>();

    public ViewModelStore() {
    }

    public final ViewModel get(String key) {
        return map.get(key);
    }

    public final void put(String key, ViewModel viewModel) {
        ViewModel old = map.put(key, viewModel);
        if (old != null) {
            old.clear();
        }
    }

    public final ViewModel putIfAbsent(String key, ViewModel viewModel) {
        ViewModel old = map.get(key);
        if (old != null) {
            return old;
        }
        map.put(key, viewModel);
        return null;
    }

    public final void clear() {
        for (Map.Entry<String, ViewModel> entry : map.entrySet()) {
            entry.getValue().clear();
        }
        map.clear();
    }

    public final int size() {
        return map.size();
    }
}
