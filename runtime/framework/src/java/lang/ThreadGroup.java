package java.lang;

public class ThreadGroup {
    private final String name;

    public ThreadGroup(String name) {
        this.name = name;
    }

    public ThreadGroup(ThreadGroup parent, String name) {
        this.name = name;
    }

    public String getName() {
        return name;
    }

    public int activeCount() {
        return 0;
    }

    public int activeGroupCount() {
        return 0;
    }

    public int enumerate(Thread[] list) {
        return 0;
    }

    public int enumerate(ThreadGroup[] list) {
        return 0;
    }

    public void interrupt() {
    }

    public void destroy() {
    }
}
