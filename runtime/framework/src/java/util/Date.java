package java.util;

public class Date implements Comparable<Date> {
    private long time;

    public Date() {
        this.time = System.currentTimeMillis();
    }

    public Date(long date) {
        this.time = date;
    }

    public long getTime() {
        return time;
    }

    public void setTime(long time) {
        this.time = time;
    }

    public boolean before(Date when) {
        return time < when.time;
    }

    public boolean after(Date when) {
        return time > when.time;
    }

    public int compareTo(Date anotherDate) {
        long a = time;
        long b = anotherDate.time;
        return a < b ? -1 : (a > b ? 1 : 0);
    }

    public boolean equals(Object obj) {
        return (obj instanceof Date) && ((Date) obj).time == time;
    }

    public int hashCode() {
        long h = time;
        return (int) (h ^ (h >>> 32));
    }

    public String toString() {
        return "Date(" + time + ")";
    }

    public java.time.Instant toInstant() { return null; }
}
