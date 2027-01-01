package android.location;

import java.util.ArrayList;
import java.util.List;

public class LocationManager {
    public static final String GPS_PROVIDER = "gps";
    public static final String NETWORK_PROVIDER = "network";
    public static final String PASSIVE_PROVIDER = "passive";
    public static final String FUSED_PROVIDER = "fused";

    public LocationManager() {}

    public Location getLastKnownLocation(String provider) {
        return null;
    }

    public boolean isProviderEnabled(String provider) {
        return false;
    }

    public List getProviders(boolean enabledOnly) {
        return new ArrayList();
    }

    public List getAllProviders() {
        return new ArrayList();
    }

    public String getBestProvider(android.location.Criteria criteria, boolean enabledOnly) {
        return null;
    }

    public void requestLocationUpdates(String provider, long minTimeMs, float minDistanceM,
            LocationListener listener) {}

    public void requestLocationUpdates(String provider, long minTimeMs, float minDistanceM,
            LocationListener listener, android.os.Looper looper) {}

    public void removeUpdates(LocationListener listener) {}

    public void requestSingleUpdate(String provider, LocationListener listener, android.os.Looper looper) {}

    public boolean addGpsStatusListener(android.location.GpsStatus.Listener listener) {
        return false;
    }
}
