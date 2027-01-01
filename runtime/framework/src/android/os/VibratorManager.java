package android.os;

public class VibratorManager {
    private final Vibrator defaultVibrator = new Vibrator();

    public VibratorManager() {}

    public Vibrator getDefaultVibrator() {
        return defaultVibrator;
    }

    public int[] getVibratorIds() {
        return new int[0];
    }

    public void cancel() {}
}
