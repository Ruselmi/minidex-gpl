package android.telephony;

public final class TelephonyDisplayInfo {
    public static final int OVERRIDE_NETWORK_TYPE_NONE = 0;
    public static final int OVERRIDE_NETWORK_TYPE_NR_NSA = 1;
    public static final int OVERRIDE_NETWORK_TYPE_LTE_CA = 2;

    private final int overrideNetworkType;

    public TelephonyDisplayInfo(int networkType, int overrideNetworkType) {
        this.overrideNetworkType = overrideNetworkType;
    }

    public int getOverrideNetworkType() {
        return overrideNetworkType;
    }
}
