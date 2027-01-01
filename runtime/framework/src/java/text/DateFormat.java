package java.text;

import java.util.Date;

public class DateFormat {
    private String pattern = "EEE MMM dd HH:mm:ss zzz yyyy";

    public DateFormat() {
    }

    protected DateFormat(String pattern) {
        this.pattern = pattern;
    }

    public static DateFormat getInstance() {
        return new DateFormat();
    }

    public String format(Date date) {
        return SimpleDateFormat.formatDate(pattern, date == null ? 0L : date.getTime());
    }

    public Date parse(String text) throws ParseException {
        return new Date(0L);
    }

    public void setTimeZone(java.util.TimeZone p0) {}
}
