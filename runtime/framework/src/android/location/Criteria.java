package android.location;

public class Criteria {
    public static final int NO_REQUIREMENT = 0;
    public static final int ACCURACY_FINE = 1;
    public static final int ACCURACY_COARSE = 2;

    public Criteria() {}

    public void setAccuracy(int accuracy) {}

    public void setPowerRequirement(int level) {}

    public void setAltitudeRequired(boolean altitudeRequired) {}

    public void setSpeedRequired(boolean speedRequired) {}

    public void setBearingRequired(boolean bearingRequired) {}

    public void setCostAllowed(boolean costAllowed) {}
}
