package androidx.lifecycle;

import java.lang.reflect.Constructor;

public class ViewModelProvider {
    private static final String DEFAULT_KEY = "androidx.lifecycle.ViewModelProvider.DefaultKey";

    public interface Factory {
        <T extends ViewModel> T create(Class<T> modelClass);
    }

    private final ViewModelStore store;
    private final Factory factory;

    public ViewModelProvider(ViewModelStoreOwner owner) {
        this(owner, new Factory() {
            @Override
            public <T extends ViewModel> T create(Class<T> modelClass) {
                return newInstance(modelClass);
            }
        });
    }

    public ViewModelProvider(ViewModelStoreOwner owner, Factory factory) {
        this(owner.getViewModelStore(), factory);
    }

    public ViewModelProvider(ViewModelStore store, Factory factory) {
        this.store = store;
        this.factory = factory != null ? factory : new Factory() {
            @Override
            public <T extends ViewModel> T create(Class<T> modelClass) {
                return newInstance(modelClass);
            }
        };
    }

    public <T extends ViewModel> T get(Class<T> modelClass) {
        String key = DEFAULT_KEY + ":" + modelClass.getName();
        return get(key, modelClass);
    }

    public <T extends ViewModel> T get(String key, Class<T> modelClass) {
        ViewModel existing = store.get(key);
        if (existing != null) {
            return (T) existing;
        }
        T created = factory.create(modelClass);
        store.put(key, created);
        return created;
    }

    private static <T extends ViewModel> T newInstance(Class<T> modelClass) {
        try {
            Constructor<T> constructor = modelClass.getDeclaredConstructor(new Class[0]);
            return constructor.newInstance(new Object[0]);
        } catch (Exception e) {
            throw new RuntimeException("Cannot create an instance of " + modelClass, e);
        }
    }
}
