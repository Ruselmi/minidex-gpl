package java.text;

import java.util.Date;

public class SimpleDateFormat extends DateFormat {
    private final String pattern;

    public SimpleDateFormat() {
        this("yyyy-MM-dd HH:mm:ss");
    }

    public SimpleDateFormat(String pattern) {
        super(pattern);
        this.pattern = pattern == null ? "yyyy-MM-dd HH:mm:ss" : pattern;
    }

    public SimpleDateFormat(String pattern, java.util.Locale locale) {
        this(pattern);
    }

    public void applyPattern(String pattern) {
    }

    public String toPattern() {
        return pattern;
    }

    public String format(Date date) {
        return formatDate(pattern, date == null ? 0L : date.getTime());
    }

    @Override
    public Date parse(String text) throws ParseException {
        return new Date(0L);
    }

    static String formatDate(String pattern, long millis) {
        long seconds = millis / 1000;
        long days = seconds / 86400;
        int secOfDay = (int) (seconds % 86400);
        if (secOfDay < 0) {
            secOfDay += 86400;
            days--;
        }
        int hh = secOfDay / 3600;
        int mm = (secOfDay % 3600) / 60;
        int ss = secOfDay % 60;
        int[] ymd = civilFromDays(days);
        int y = ymd[0];
        int mo = ymd[1];
        int d = ymd[2];
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < pattern.length(); i++) {
            char c = pattern.charAt(i);
            boolean quoted = false;
            if (c == '\'') {
                quoted = true;
                i++;
                while (i < pattern.length() && pattern.charAt(i) != '\'') {
                    sb.append(pattern.charAt(i));
                    i++;
                }
                continue;
            }
            if (c == 'y') {
                sb.append(pad(y, 4));
            } else if (c == 'M') {
                sb.append(pad(mo, 2));
            } else if (c == 'd') {
                sb.append(pad(d, 2));
            } else if (c == 'H') {
                sb.append(pad(hh, 2));
            } else if (c == 'm') {
                sb.append(pad(mm, 2));
            } else if (c == 's') {
                sb.append(pad(ss, 2));
            } else if (c == 'S') {
                sb.append(pad((int) (millis % 1000), 3));
            } else {
                sb.append(c);
            }
        }
        return sb.toString();
    }

    private static String pad(int v, int width) {
        String s = String.valueOf(v);
        while (s.length() < width) {
            s = "0" + s;
        }
        return s;
    }

    private static int[] civilFromDays(long z) {
        long era = (z >= 0 ? z : z - 146096) / 146097;
        long doe = z - era * 146097;
        long yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        long y = yoe + era * 400;
        long doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        long mp = (5 * doy + 2) / 153;
        int d = (int) (doy - (153 * mp + 2) / 5 + 1);
        int m = (int) (mp < 10 ? mp + 3 : mp - 9);
        if (m <= 2) {
            y++;
        }
        return new int[] {(int) y, m, d};
    }

}
