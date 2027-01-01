package android.net;

public class ConnectivityManager {
    public static final int TYPE_NONE = -1;
    public static final int TYPE_MOBILE = 0;
    public static final int TYPE_WIFI = 1;
    public static final int TYPE_WIMAX = 6;
    public static final int TYPE_ETHERNET = 9;
    public static final int TYPE_VPN = 17;

    public static final int TRANSPORT_CELLULAR = 0;
    public static final int TRANSPORT_WIFI = 1;
    public static final int TRANSPORT_BLUETOOTH = 2;
    public static final int TRANSPORT_ETHERNET = 3;
    public static final int TRANSPORT_VPN = 4;

    public static final int NET_CAPABILITY_INTERNET = 12;
    public static final int NET_CAPABILITY_NOT_RESTRICTED = 13;
    public static final int NET_CAPABILITY_NOT_METERED = 11;
    public static final int NET_CAPABILITY_VALIDATED = 16;
    public static final int NET_CAPABILITY_CAPTIVE_PORTAL = 17;

    public ConnectivityManager() {}

    public NetworkInfo getActiveNetworkInfo() {
        return new NetworkInfo(TYPE_NONE, 0, "none", "none");
    }

    public NetworkInfo getNetworkInfo(int networkType) {
        return new NetworkInfo(TYPE_NONE, 0, "none", "none");
    }

    public Network getActiveNetwork() {
        return null;
    }

    public NetworkCapabilities getNetworkCapabilities(Network network) {
        return null;
    }

    public LinkProperties getLinkProperties(Network network) {
        return null;
    }

    public boolean isActiveNetworkMetered() {
        return false;
    }

    public boolean isActiveNetworkValidated() {
        return false;
    }

    public void registerDefaultNetworkCallback(ConnectivityManager.NetworkCallback networkCallback) {}

    public void registerDefaultNetworkCallback(ConnectivityManager.NetworkCallback networkCallback,
            android.os.Handler handler) {}

    public void registerNetworkCallback(NetworkRequest request,
            ConnectivityManager.NetworkCallback networkCallback) {}

    public void unregisterNetworkCallback(ConnectivityManager.NetworkCallback networkCallback) {}

    public void requestNetwork(NetworkRequest request,
            ConnectivityManager.NetworkCallback networkCallback) {}

    public void bindProcessToNetwork(Network network) {}

    public Network getBoundNetworkForProcess() {
        return null;
    }

    public NetworkInfo[] getAllNetworkInfo() {
        return new NetworkInfo[0];
    }

    public abstract static class NetworkCallback {
        public NetworkCallback() {}

        public void onAvailable(Network network) {}

        public void onLost(Network network) {}

        public void onCapabilitiesChanged(Network network, NetworkCapabilities networkCapabilities) {}

        public void onLinkPropertiesChanged(Network network, LinkProperties linkProperties) {}

        public void onUnavailable() {}
    }
}
