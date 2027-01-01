package android.os;

public class VibrationEffect {
    public static final int DEFAULT_AMPLITUDE = -1;

    private final long duration;
    private final long[] timings;
    private final int amplitude;

    private VibrationEffect(long duration, long[] timings, int amplitude) {
        this.duration = duration;
        this.timings = timings;
        this.amplitude = amplitude;
    }

    public static VibrationEffect createOneShot(long milliseconds, int amplitude) {
        return new VibrationEffect(milliseconds, null, amplitude);
    }

    public static VibrationEffect createWaveform(long[] timings, int repeat) {
        return new VibrationEffect(-1L, timings, DEFAULT_AMPLITUDE);
    }

    public static VibrationEffect createWaveform(long[] timings, int[] amplitudes, int repeat) {
        return new VibrationEffect(-1L, timings, DEFAULT_AMPLITUDE);
    }

    public long getDuration() {
        return duration;
    }

    public int getAmplitude() {
        return amplitude;
    }

    public long[] getTimings() {
        return timings != null ? timings : new long[0];
    }
}
