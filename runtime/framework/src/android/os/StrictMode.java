package android.os;

public class StrictMode {
    public static class ThreadPolicy {
        public static class Builder {
            public Builder() {}

            public Builder(ThreadPolicy policy) {}

            public Builder detectAll() {
                return this;
            }

            public Builder detectDiskReads() {
                return this;
            }

            public Builder detectDiskWrites() {
                return this;
            }

            public Builder detectNetwork() {
                return this;
            }

            public Builder detectCustomSlowCalls() {
                return this;
            }

            public Builder permitDiskReads() {
                return this;
            }

            public Builder permitDiskWrites() {
                return this;
            }

            public Builder penaltyLog() {
                return this;
            }

            public Builder penaltyDeath() {
                return this;
            }

            public Builder penaltyDialog() {
                return this;
            }

            public Builder penaltyFlashScreen() {
                return this;
            }

            public Builder penaltyDropBox() {
                return this;
            }

            public ThreadPolicy build() {
                return new ThreadPolicy();
            }
        
    public android.os.StrictMode.ThreadPolicy.Builder detectResourceMismatches() { return null; }
    public android.os.StrictMode.ThreadPolicy.Builder detectUnbufferedIo() { return null; }
    public android.os.StrictMode.ThreadPolicy.Builder permitUnbufferedIo() { return null; }
}

        private ThreadPolicy() {}

        public String toString() {
            return "StrictMode.ThreadPolicy";
        }
    }

    public static class VmPolicy {
        public static class Builder {
            public Builder() {}

            public Builder(android.os.StrictMode.VmPolicy policy) {}

            public Builder detectAll() {
                return this;
            }

            public Builder detectLeakedClosableObjects() {
                return this;
            }

            public Builder detectLeakedSqlLiteObjects() {
                return this;
            }

            public Builder penaltyLog() {
                return this;
            }

            public Builder penaltyDeath() {
                return this;
            }

            public VmPolicy build() {
                return new VmPolicy();
            }
        
    public android.os.StrictMode.VmPolicy.Builder permitUnsafeIntentLaunch() { return null; }
}

        private VmPolicy() {}

        public String toString() {
            return "StrictMode.VmPolicy";
        }
    }

    private static final ThreadPolicy POLICY = new ThreadPolicy();
    private static final VmPolicy VM_POLICY = new VmPolicy();

    public StrictMode() {}

    public static void setThreadPolicy(ThreadPolicy policy) {}

    public static ThreadPolicy getThreadPolicy() {
        return POLICY;
    }

    public static ThreadPolicy allowThreadDiskReads() {
        return POLICY;
    }

    public static ThreadPolicy allowThreadDiskWrites() {
        return POLICY;
    }

    public static void setVmPolicy(VmPolicy policy) {}

    public static VmPolicy getVmPolicy() {
        return VM_POLICY;
    }

    public static void enableDefaults() {}
}
