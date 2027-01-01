package java.lang;

public class ClassLoader {
    protected ClassLoader() {}

    protected ClassLoader(ClassLoader parent) {}

    protected native Class<?> loadClass(String name, boolean resolve)
            throws ClassNotFoundException;
}
