package android.telephony;

import java.util.concurrent.Executor;

public class TelephonyManager {
    public static final int PHONE_TYPE_NONE = 0;
    public static final int PHONE_TYPE_GSM = 1;
    public static final int PHONE_TYPE_CDMA = 2;
    public static final int PHONE_TYPE_SIP = 3;

    public static final int NETWORK_TYPE_UNKNOWN = 0;
    public static final int NETWORK_TYPE_GPRS = 1;
    public static final int NETWORK_TYPE_EDGE = 2;
    public static final int NETWORK_TYPE_UMTS = 3;
    public static final int NETWORK_TYPE_HSDPA = 8;
    public static final int NETWORK_TYPE_HSUPA = 9;
    public static final int NETWORK_TYPE_HSPA = 10;
    public static final int NETWORK_TYPE_LTE = 13;
    public static final int NETWORK_TYPE_NR = 20;

    public TelephonyManager() {}

    public int getPhoneCount() {
        return 1;
    }

    public int getNetworkType() {
        return NETWORK_TYPE_UNKNOWN;
    }

    public int getDataNetworkType() {
        return NETWORK_TYPE_UNKNOWN;
    }

    public int getPhoneType() {
        return PHONE_TYPE_NONE;
    }

    public String getNetworkOperator() {
        return "";
    }

    public String getNetworkOperatorName() {
        return "";
    }

    public String getSimOperator() {
        return "";
    }

    public String getSimOperatorName() {
        return "";
    }

    public String getNetworkCountryIso() {
        return "";
    }

    public String getSimCountryIso() {
        return "";
    }

    public String getImei() {
        return null;
    }

    public String getImei(int slotIndex) {
        return null;
    }

    public String getDeviceId() {
        return null;
    }

    public String getDeviceId(int slotIndex) {
        return null;
    }

    public String getMeid() {
        return null;
    }

    public String getSubscriberId() {
        return null;
    }

    public String getLine1Number() {
        return null;
    }

    public String getSimSerialNumber() {
        return null;
    }

    public boolean isDataEnabled() {
        return false;
    }

    public boolean isNetworkRoaming() {
        return false;
    }

    public int getSimState() {
        return 0;
    }

    public int getDataState() {
        return 0;
    }

    public boolean isSmsCapable() {
        return false;
    }

    public void registerTelephonyCallback(Executor executor, TelephonyCallback callback) {}

    public void registerTelephonyCallback(TelephonyCallback callback) {}

    public void unregisterTelephonyCallback(TelephonyCallback callback) {}
}
