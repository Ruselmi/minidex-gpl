package android.telephony;

public abstract class TelephonyCallback {
    public TelephonyCallback() {}

    public interface DataActivityListener {
        void onDataActivity(int direction);
    }

    public interface DataConnectionStateListener {
        void onDataConnectionStateChanged(int state, int networkType);
    }

    public interface DisplayInfoListener {
        void onDisplayInfoChanged(TelephonyDisplayInfo telephonyDisplayInfo);
    }

    public interface ServiceStateListener {
        void onServiceStateChanged(android.telephony.ServiceState serviceState);
    }
}
