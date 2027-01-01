package android.os;

public final class ServiceManager {
    private ServiceManager() {}

    public static IBinder getService(String name) {
        return null;
    }

    public static IBinder getService(String name, boolean instance) {
        return null;
    }

    public static IBinder checkService(String name) {
        return null;
    }

    public static void addService(String name, IBinder service) {}

    public static void addService(String name, IBinder service, boolean allowIsolated) {}

    public static String[] listServices() {
        return new String[0];
    }

    public static String[] listServices(int dumpPriority) {
        return new String[0];
    }

    public static void initServiceCache(java.util.Map cache) {}
}
