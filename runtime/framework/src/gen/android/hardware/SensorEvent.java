package android.hardware;

public class SensorEvent {
    public final float[] values;
    public Sensor sensor;
    public int accuracy;
    public long timestamp;

    public SensorEvent(int valueSize) {
        values = new float[valueSize > 0 ? valueSize : 0];
    }

    public SensorEvent(Sensor sensor, int valueSize, long timestamp) {
        this(valueSize);
        this.sensor = sensor;
        this.timestamp = timestamp;
    }
}
