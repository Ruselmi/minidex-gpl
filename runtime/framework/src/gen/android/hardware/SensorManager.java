package android.hardware;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

public class SensorManager {
    public static final int SENSOR_DELAY_FASTEST = 0;
    public static final int SENSOR_DELAY_GAME = 1;
    public static final int SENSOR_DELAY_UI = 2;
    public static final int SENSOR_DELAY_NORMAL = 3;

    public static final int AXIS_X = 1;
    public static final int AXIS_Y = 2;
    public static final int AXIS_Z = 3;
    public static final int AXIS_MINUS_X = 129;
    public static final int AXIS_MINUS_Y = 130;
    public static final int AXIS_MINUS_Z = 131;

    public static final int DATA_X = 0;
    public static final int DATA_Y = 1;
    public static final int DATA_Z = 2;
    public static final int DATA_WX = 3;
    public static final int DATA_WY = 4;
    public static final int DATA_WZ = 5;
    public static final int DATA_MAG_X = 6;
    public static final int DATA_MAG_Y = 7;
    public static final int DATA_MAG_Z = 8;
    public static final int DATA_RV_X = 9;
    public static final int DATA_RV_Y = 10;
    public static final int DATA_RV_Z = 11;
    public static final int DATA_RV_W = 12;

    public static final float GRAVITY_EARTH = 9.80665f;

    private final HashMap<Integer, Sensor> sensors = new HashMap<Integer, Sensor>();
    private final HashMap<SensorEventListener, ArrayList<Sensor>> listeners =
            new HashMap<SensorEventListener, ArrayList<Sensor>>();
    private final Sensor defaultAccelerometer;

    public SensorManager() {
        addSensor(Sensor.TYPE_ACCELEROMETER, "accelerometer", "MiniDex", 0.0f, 9.8f, 0.01f, 0.2f);
        addSensor(Sensor.TYPE_MAGNETIC_FIELD, "magnetic_field", "MiniDex", 0.0f, 200.0f, 0.1f, 0.2f);
        addSensor(Sensor.TYPE_GYROSCOPE, "gyroscope", "MiniDex", 0.0f, 10.0f, 0.001f, 0.2f);
        addSensor(Sensor.TYPE_LIGHT, "light", "MiniDex", 0.0f, 1000.0f, 1.0f, 0.2f);
        addSensor(Sensor.TYPE_PROXIMITY, "proximity", "MiniDex", 0.0f, 8.0f, 1.0f, 0.2f);
        addSensor(Sensor.TYPE_GRAVITY, "gravity", "MiniDex", 0.0f, 9.8f, 0.01f, 0.2f);
        addSensor(Sensor.TYPE_LINEAR_ACCELERATION, "linear_acceleration", "MiniDex", 0.0f, 9.8f, 0.01f, 0.2f);
        addSensor(Sensor.TYPE_ROTATION_VECTOR, "rotation_vector", "MiniDex", 0.0f, 1.0f, 0.001f, 0.2f);
        addSensor(Sensor.TYPE_STEP_COUNTER, "step_counter", "MiniDex", 0.0f, 1000000.0f, 1.0f, 0.2f);
        addSensor(Sensor.TYPE_STEP_DETECTOR, "step_detector", "MiniDex", 0.0f, 1.0f, 1.0f, 0.2f);
        addSensor(Sensor.TYPE_PRESSURE, "pressure", "MiniDex", 0.0f, 1100.0f, 0.01f, 0.2f);
        addSensor(Sensor.TYPE_AMBIENT_TEMPERATURE, "ambient_temperature", "MiniDex", 0.0f, 100.0f, 0.1f, 0.2f);
        addSensor(Sensor.TYPE_RELATIVE_HUMIDITY, "relative_humidity", "MiniDex", 0.0f, 100.0f, 0.1f, 0.2f);
        defaultAccelerometer = sensors.get(Integer.valueOf(Sensor.TYPE_ACCELEROMETER));
    }

    private Sensor addSensor(int type, String name, String vendor, float version, float range, float resolution, float power) {
        Sensor sensor = new Sensor(type, name, vendor, (int) version, range, resolution, power);
        sensors.put(Integer.valueOf(type), sensor);
        return sensor;
    }

    public Sensor getDefaultSensor(int type) {
        return sensors.get(Integer.valueOf(type));
    }

    public Sensor getDefaultSensor(int type, boolean wakeUp) {
        return getDefaultSensor(type);
    }

    public List<Sensor> getSensorList(int type) {
        ArrayList<Sensor> out = new ArrayList<Sensor>();
        if (type == Sensor.TYPE_ALL) {
            out.addAll(sensors.values());
        } else {
            Sensor sensor = sensors.get(Integer.valueOf(type));
            if (sensor != null) {
                out.add(sensor);
            }
        }
        return out;
    }

    public List<Sensor> getSensors() {
        return getSensorList(Sensor.TYPE_ALL);
    }

    public boolean registerListener(SensorEventListener listener, Sensor sensor, int samplingPeriodUs) {
        return registerListener(listener, sensor, samplingPeriodUs, null);
    }

    public boolean registerListener(SensorEventListener listener, Sensor sensor, int samplingPeriodUs, android.os.Handler handler) {
        if (listener == null || sensor == null) {
            return false;
        }
        ArrayList<Sensor> list = listeners.get(listener);
        if (list == null) {
            list = new ArrayList<Sensor>();
            listeners.put(listener, list);
        }
        if (!list.contains(sensor)) {
            list.add(sensor);
        }
        return true;
    }

    public boolean registerListener(SensorEventListener listener, Sensor sensor, int samplingPeriodUs, int maxReportLatencyUs) {
        return registerListener(listener, sensor, samplingPeriodUs, (android.os.Handler) null);
    }

    public boolean registerListener(SensorEventListener listener, Sensor sensor, int samplingPeriodUs, int maxReportLatencyUs, android.os.Handler handler) {
        return registerListener(listener, sensor, samplingPeriodUs, handler);
    }

    public void unregisterListener(SensorEventListener listener) {
        listeners.remove(listener);
    }

    public void unregisterListener(SensorEventListener listener, Sensor sensor) {
        ArrayList<Sensor> list = listeners.get(listener);
        if (list != null) {
            list.remove(sensor);
            if (list.isEmpty()) {
                listeners.remove(listener);
            }
        }
    }

    public boolean flush(SensorEventListener listener) {
        return listener != null && listeners.containsKey(listener);
    }

    public int getNumListeners() {
        return listeners.size();
    }

    public static void getRotationMatrixFromVector(float[] R, float[] rotationVector) {}

    public static boolean remapCoordinateSystem(float[] inR, int X, int Y, float[] outR) {
        return false;
    }

    public static float getAltitude(float pressure, float pressure0) {
        return 0.0f;
    }

    public static void getAngleChange(float[] angleChange, float[] R, float[] prevR) {}

    public static void getQuaternionFromVector(float[] Q, float[] rv) {}

    public static float[] getOrientation(float[] R, float[] values) {
        return values;
    }

    public static void getRotationMatrix(float[] R, float[] gravity, float[] geomagnetic) {}
}
