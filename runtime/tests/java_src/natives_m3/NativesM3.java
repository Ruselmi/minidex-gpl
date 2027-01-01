import java.io.InputStream;

public class NativesM3 {
    public static void main(String[] args) throws Exception {
        try {
            System.loadLibrary("minidex_m3_fake");
            System.load("minidex_m3_fake");
        } catch (Throwable t) {
        }
        System.gc();
        System.out.println("load:done");
        System.out.println("propMissing:" + (System.getProperty("minidex.m3.missing") == null));
        System.out.println("propDefault:" + System.getProperty("minidex.m3.missing", "fallback"));
        System.out.println("propDefaultUnused:" + (System.getProperty("os.name", "fallback").length() > 0));
        System.out.println("propOs:" + (System.getProperty("os.name").length() > 0));
        System.out.println("propArch:" + (System.getProperty("os.arch").length() > 0));
        System.out.println("propVersion:" + (System.getProperty("java.version").length() > 0));
        System.out.println("propVendor:" + (System.getProperty("java.vendor").length() > 0));
        System.out.println("propHome:" + (System.getProperty("user.home").length() > 0));
        System.out.println("propDir:" + (System.getProperty("user.dir").length() > 0));
        System.out.println("propPath:" + (System.getProperty("java.class.path").length() > 0));
        System.out.println("propSep:" + (System.getProperty("file.separator").length() > 0));
        System.out.println("lineMatch:" + System.lineSeparator().equals(System.getProperty("line.separator")));
        System.out.println("lineHasNL:" + System.lineSeparator().contains("\n"));
        System.out.println("envFound:" + (System.getenv("PATH") != null && System.getenv("PATH").length() > 0));
        System.out.println("envMissing:" + (System.getenv("MINIDEX_M3_NO_SUCH_VAR") == null));
        Object a = new Object();
        System.out.println("idStable:" + (System.identityHashCode(a) == System.identityHashCode(a)));
        System.out.println("idNull:" + (System.identityHashCode(null) == 0));
        Runtime rt = Runtime.getRuntime();
        System.out.println("rtNonNull:" + (rt != null));
        System.out.println("rtSame:" + (Runtime.getRuntime() == rt));
        System.out.println("cpuPositive:" + (rt.availableProcessors() > 0));
        long max = rt.maxMemory();
        long total = rt.totalMemory();
        long free = rt.freeMemory();
        System.out.println("mem:" + (max > 0 && total > 0 && free >= 0 && free <= total && max >= total));
        rt.gc();
        System.out.println("rtGc:done");
        ClassLoader cl = ClassLoader.getSystemClassLoader();
        System.out.println("clNonNull:" + (cl != null));
        System.out.println("clSame:" + (ClassLoader.getSystemClassLoader() == cl));
        InputStream in = cl.getResourceAsStream("minidex/m3/absent-resource.txt");
        System.out.println("resNull:" + (in == null));
        System.out.println("loadedClass:" + cl.loadClass("NativesM3").getName());
        try {
            cl.loadClass("minidex.m3.NoSuchClass");
            System.out.println("cnf:bad");
        } catch (ClassNotFoundException e) {
            System.out.println("cnf:ok");
        }
        System.out.println("classLoaderStable:" + (NativesM3.class.getClassLoader() == NativesM3.class.getClassLoader()));
        Thread t = Thread.currentThread();
        System.out.println("threadIdPositive:" + (t.getId() > 0));
        System.out.println("threadIdStable:" + (t.getId() == t.getId()));
        System.out.println("threadNamed:" + (t.getName().length() > 0));
    }
}
