package android.hardware;

public class Sensor {
    public static final int TYPE_ALL = -1;
    public static final int TYPE_ACCELEROMETER = 1;
    public static final int TYPE_MAGNETIC_FIELD = 2;
    public static final int TYPE_ORIENTATION = 3;
    public static final int TYPE_GYROSCOPE = 4;
    public static final int TYPE_LIGHT = 5;
    public static final int TYPE_PRESSURE = 6;
    public static final int TYPE_TEMPERATURE = 7;
    public static final int TYPE_PROXIMITY = 8;
    public static final int TYPE_GRAVITY = 9;
    public static final int TYPE_LINEAR_ACCELERATION = 10;
    public static final int TYPE_ROTATION_VECTOR = 11;
    public static final int TYPE_RELATIVE_HUMIDITY = 12;
    public static final int TYPE_AMBIENT_TEMPERATURE = 13;
    public static final int TYPE_MAGNETIC_FIELD_UNCALIBRATED = 14;
    public static final int TYPE_GAME_ROTATION_VECTOR = 15;
    public static final int TYPE_GYROSCOPE_UNCALIBRATED = 16;
    public static final int TYPE_SIGNIFICANT_MOTION = 17;
    public static final int TYPE_STEP_DETECTOR = 18;
    public static final int TYPE_STEP_COUNTER = 19;
    public static final int TYPE_GEOMAGNETIC_ROTATION_VECTOR = 20;
    public static final int TYPE_HEART_RATE = 21;
    public static final int TYPE_POSE_6DOF = 28;
    public static final int TYPE_STATIONARY_DETECT = 29;
    public static final int TYPE_MOTION_DETECT = 30;
    public static final int TYPE_HEART_BEAT = 31;
    public static final int TYPE_LOW_LATENCY_OFFBODY_DETECT = 34;
    public static final int TYPE_ACCELEROMETER_UNCALIBRATED = 35;

    public static final int REPORTING_MODE_CONTINUOUS = 0;
    public static final int REPORTING_MODE_ON_CHANGE = 1;
    public static final int REPORTING_MODE_ONE_SHOT = 2;
    public static final int REPORTING_MODE_SPECIAL_TRIGGER = 3;

    private int type;
    private String name = "";
    private String vendor = "";
    private int version;
    private float maximumRange;
    private float resolution;
    private float power;
    private int minDelay;
    private int maxDelay;
    private int fifoMaxEventCount;
    private int reportingMode;
    private boolean wakeUpSensor;
    private boolean dynamicSensor;
    private boolean additionalInfoSupported;

    public Sensor() {}

    public Sensor(int type, String name, String vendor, int version, float maximumRange, float resolution, float power) {
        this.type = type;
        this.name = name != null ? name : "";
        this.vendor = vendor != null ? vendor : "";
        this.version = version;
        this.maximumRange = maximumRange;
        this.resolution = resolution;
        this.power = power;
    }

    public int getType() {
        return type;
    }

    public String getName() {
        return name;
    }

    public String getVendor() {
        return vendor;
    }

    public int getVersion() {
        return version;
    }

    public float getMaximumRange() {
        return maximumRange;
    }

    public float getResolution() {
        return resolution;
    }

    public float getPower() {
        return power;
    }

    public int getMinDelay() {
        return minDelay;
    }

    public int getMaxDelay() {
        return maxDelay;
    }

    public int getFifoMaxEventCount() {
        return fifoMaxEventCount;
    }

    public int getFifoReservedEventCount() {
        return fifoMaxEventCount;
    }

    public int getHighestDirectReportRateLevel() {
        return 0;
    }

    public int getReportingMode() {
        return reportingMode;
    }

    public boolean isWakeUpSensor() {
        return wakeUpSensor;
    }

    public boolean isDynamicSensor() {
        return dynamicSensor;
    }

    public boolean isAdditionalInfoSupported() {
        return additionalInfoSupported;
    }

    public boolean hasAdditionalInfo() {
        return false;
    }

    public int getStringType() {
        return type;
    }

    public String toString() {
        return "Sensor{type=" + type + ", name=" + name + "}";
    }
}
