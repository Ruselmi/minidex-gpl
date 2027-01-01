package android.location;

public class Location {
    public static final int FORMAT_DEGREES = 0;
    public static final int FORMAT_MINUTES = 1;
    public static final int FORMAT_SECONDS = 2;

    private double latitude;
    private double longitude;
    private double altitude;
    private float accuracy = 0.0f;
    private float speed = 0.0f;
    private float bearing = 0.0f;
    private long time = 0L;
    private long elapsedRealtimeNanos = 0L;
    private String provider;

    public Location(String provider) {
        this.provider = provider;
    }

    public Location(Location l) {
        if (l != null) {
            this.provider = l.provider;
            this.latitude = l.latitude;
            this.longitude = l.longitude;
            this.altitude = l.altitude;
            this.accuracy = l.accuracy;
            this.speed = l.speed;
            this.bearing = l.bearing;
            this.time = l.time;
            this.elapsedRealtimeNanos = l.elapsedRealtimeNanos;
        }
    }

    public String getProvider() {
        return provider;
    }

    public void setProvider(String provider) {
        this.provider = provider;
    }

    public double getLatitude() {
        return latitude;
    }

    public void setLatitude(double latitude) {
        this.latitude = latitude;
    }

    public double getLongitude() {
        return longitude;
    }

    public void setLongitude(double longitude) {
        this.longitude = longitude;
    }

    public double getAltitude() {
        return altitude;
    }

    public void setAltitude(double altitude) {
        this.altitude = altitude;
    }

    public float getAccuracy() {
        return accuracy;
    }

    public void setAccuracy(float accuracy) {
        this.accuracy = accuracy;
    }

    public boolean hasAccuracy() {
        return accuracy > 0.0f;
    }

    public float getSpeed() {
        return speed;
    }

    public void setSpeed(float speed) {
        this.speed = speed;
    }

    public float getBearing() {
        return bearing;
    }

    public void setBearing(float bearing) {
        this.bearing = bearing;
    }

    public long getTime() {
        return time;
    }

    public void setTime(long time) {
        this.time = time;
    }

    public long getElapsedRealtimeNanos() {
        return elapsedRealtimeNanos;
    }

    public void setElapsedRealtimeNanos(long time) {
        this.elapsedRealtimeNanos = time;
    }

    public String toString() {
        return "Location[" + provider + "," + latitude + "," + longitude + ",acc=" + accuracy
                + ",time=" + time + "]";
    }
}
