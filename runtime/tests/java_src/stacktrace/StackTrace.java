public class StackTrace {
    static void level3() {
        throw new IllegalStateException("boom");
    }

    static void level2() {
        level3();
    }

    static void level1() {
        level2();
    }

    public static void main(String[] args) {
        try {
            level1();
        } catch (RuntimeException e) {
            StackTraceElement[] trace = e.getStackTrace();
            System.out.println("caught=" + (e instanceof IllegalStateException));
            System.out.println("trace_ok=" + (trace != null && trace.length >= 0));
            System.out.println("trace_frames=" + trace.length);
            if (trace.length > 0) {
                System.out.println("first=" + trace[0].getClassName() + "." + trace[0].getMethodName());
                System.out.println("line=" + trace[0].getLineNumber());
                System.out.println("element=" + trace[0].toString());
            }
            e.printStackTrace();
            System.out.println("--printstream--");
            e.printStackTrace(System.out);
        }
        Thread current = Thread.currentThread();
        StackTraceElement[] currentTrace = current.getStackTrace();
        System.out.println("current_ok=" + (currentTrace != null));
        System.out.println("current_frames=" + currentTrace.length);
        Throwable fresh = new Throwable("plain");
        StackTraceElement[] freshTrace = fresh.getStackTrace();
        System.out.println("fresh_ok=" + (freshTrace != null));
        System.out.println("fresh_frames=" + freshTrace.length);
    }
}
