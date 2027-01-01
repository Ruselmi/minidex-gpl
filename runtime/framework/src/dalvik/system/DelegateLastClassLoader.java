package dalvik.system;

import java.lang.ClassLoader;

public class DelegateLastClassLoader extends ClassLoader {
    public DelegateLastClassLoader(String dexPath, ClassLoader parent) {
        super(parent);
    }

    public DelegateLastClassLoader(String dexPath, String librarySearchPath, ClassLoader parent) {
        super(parent);
    }
}
