package dalvik.system;

import java.lang.ClassLoader;

public class PathClassLoader extends ClassLoader {
    public PathClassLoader(String dexPath, ClassLoader parent) {
        super(parent);
    }

    public PathClassLoader(String dexPath, String librarySearchPath, ClassLoader parent) {
        super(parent);
    }

    @Override
    public Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
        return super.loadClass(name, resolve);
    }
}
