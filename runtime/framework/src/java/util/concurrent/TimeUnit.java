package java.util.concurrent;

public final class TimeUnit {
    private static final long NANO = 1L;
    private static final long MICRO = 1000L;
    private static final long MILLI = 1000000L;
    private static final long SECOND = 1000000000L;
    private static final long MINUTE = 60L * SECOND;
    private static final long HOUR = 60L * MINUTE;
    private static final long DAY = 24L * HOUR;

    public static final TimeUnit NANOSECONDS = new TimeUnit("NANOSECONDS", 0, NANO);
    public static final TimeUnit MICROSECONDS = new TimeUnit("MICROSECONDS", 1, MICRO);
    public static final TimeUnit MILLISECONDS = new TimeUnit("MILLISECONDS", 2, MILLI);
    public static final TimeUnit SECONDS = new TimeUnit("SECONDS", 3, SECOND);
    public static final TimeUnit MINUTES = new TimeUnit("MINUTES", 4, MINUTE);
    public static final TimeUnit HOURS = new TimeUnit("HOURS", 5, HOUR);
    public static final TimeUnit DAYS = new TimeUnit("DAYS", 6, DAY);

    private final String name;
    private final int ordinal;
    private final long nanos;

    private TimeUnit(String name, int ordinal, long nanos) {
        this.name = name;
        this.ordinal = ordinal;
        this.nanos = nanos;
    }

    public String name() {
        return name;
    }

    public int ordinal() {
        return ordinal;
    }

    private long convert(long d, long targetNanos) {
        return d * nanos / targetNanos;
    }

    public long toNanos(long d) {
        return convert(d, NANO);
    }

    public long toMicros(long d) {
        return convert(d, MICRO);
    }

    public long toMillis(long d) {
        return convert(d, MILLI);
    }

    public long toSeconds(long d) {
        return convert(d, SECOND);
    }

    public long toMinutes(long d) {
        return convert(d, MINUTE);
    }

    public long toHours(long d) {
        return convert(d, HOUR);
    }

    public long toDays(long d) {
        return convert(d, DAY);
    }

    public void sleep(long timeout) throws InterruptedException {
        Thread.sleep(toMillis(timeout));
    }

    public static TimeUnit valueOf(String name) {
        if ("NANOSECONDS".equals(name)) {
            return NANOSECONDS;
        } else if ("MICROSECONDS".equals(name)) {
            return MICROSECONDS;
        } else if ("MILLISECONDS".equals(name)) {
            return MILLISECONDS;
        } else if ("SECONDS".equals(name)) {
            return SECONDS;
        } else if ("MINUTES".equals(name)) {
            return MINUTES;
        } else if ("HOURS".equals(name)) {
            return HOURS;
        } else if ("DAYS".equals(name)) {
            return DAYS;
        }
        throw new IllegalArgumentException("No enum constant " + name);
    }

    public static TimeUnit[] values() {
        return new TimeUnit[] {NANOSECONDS, MICROSECONDS, MILLISECONDS, SECONDS, MINUTES, HOURS, DAYS};
    }

    public String toString() {
        return name;
    }

    public long convert(long p0, java.util.concurrent.TimeUnit p1) { return 0L; }
}
