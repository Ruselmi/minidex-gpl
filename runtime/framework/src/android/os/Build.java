package android.os;

public class Build {
    public static String MANUFACTURER = "minidex";
    public static String BRAND = "minidex";
    public static String MODEL = "minidex-runtime";
    public static String DEVICE = "minidex";
    public static String PRODUCT = "minidex_runtime";
    public static String FINGERPRINT = "minidex/minidex_runtime/minidex:17/MDEX/1:userdebug/test-keys";
    public static String ID = "MDEX";
    public static String TYPE = "userdebug";
    public static String BOARD = "minidex";
    public static String HARDWARE = "minidex";
    public static String TAGS = "test-keys";
    public static String DISPLAY = "MDEX.1";
    public static String BOOTLOADER = "unknown";
    public static String CPU_ABI = "arm64-v8a";
    public static String CPU_ABI2 = "";
    public static String SOC_MANUFACTURER = "minidex";
    public static String SOC_MODEL = "minidex";
    public static String HOST = "minidex";
    public static String USER = "minidex";
    public static String SERIAL = "unknown";
    public static String[] SUPPORTED_ABIS = new String[] { "arm64-v8a" };
    public static String[] SUPPORTED_32_BIT_ABIS = new String[] { "armeabi-v7a" };
    public static String[] SUPPORTED_64_BIT_ABIS = new String[] { "arm64-v8a" };
    public static String RADIO_VERSION = "";
    public static final long TIME = 1700000000000L;

    public static class VERSION {
        public static final int SDK_INT = 37;
        public static String RELEASE = "17";
        public static String CODENAME = "REL";
        public static String INCREMENTAL = "1";
        public static String BASE_OS = "";
        public static String SECURITY_PATCH = "2027-01-01";
        public static String PREVIEW_SDK_FINGERPRINT = FINGERPRINT;

        public VERSION() {}
    }

    public static class VERSION_CODES {
        public static final int BASE = 1;
        public static final int GINGERBREAD = 9;
        public static final int ICE_CREAM_SANDWICH = 14;
        public static final int JELLY_BEAN = 16;
        public static final int JELLY_BEAN_MR2 = 18;
        public static final int KITKAT = 19;
        public static final int LOLLIPOP = 21;
        public static final int LOLLIPOP_MR1 = 22;
        public static final int M = 23;
        public static final int N = 24;
        public static final int N_MR1 = 25;
        public static final int O = 26;
        public static final int O_MR1 = 27;
        public static final int P = 28;
        public static final int Q = 29;
        public static final int R = 30;
        public static final int S = 31;
        public static final int S_V2 = 32;
        public static final int TIRAMISU = 33;
        public static final int UPSIDE_DOWN_CAKE = 34;
        public static final int VANILLA_ICE_CREAM = 35;
        public static final int BAKLAVA = 36;
        public static final int CINNAMON_BUN = 37;

        public VERSION_CODES() {}
    }

    public Build() {}

    public static String getRadioVersion() {
        return "";
    }

    public static String getSerial() {
        return "unknown";
    }
}
