package android.location;

public class GpsStatus {
    public interface Listener {
        void onGpsStatusChanged(int event);
    }

    public interface NmeaListener {
        void onNmeaReceived(long timestamp, String nmea);
    }

    private GpsStatus() {}
}
