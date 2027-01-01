package android.os;

import java.util.Locale;

public final class LocaleList {
    private static LocaleList defaultList = new LocaleList(new Locale[] { Locale.getDefault() });

    private final Locale[] locales;

    public LocaleList(Locale... locales) {
        if (locales == null || locales.length == 0) {
            this.locales = new Locale[] { Locale.getDefault() };
        } else {
            this.locales = new Locale[locales.length];
            for (int i = 0; i < locales.length; i++) {
                this.locales[i] = locales[i] != null ? locales[i] : Locale.getDefault();
            }
        }
    }

    public int size() {
        return locales.length;
    }

    public Locale get(int index) {
        if (index < 0 || index >= locales.length) {
            return null;
        }
        return locales[index];
    }

    public boolean isEmpty() {
        return locales.length == 0;
    }

    public int indexOf(Locale locale) {
        for (int i = 0; i < locales.length; i++) {
            if (locales[i].equals(locale)) {
                return i;
            }
        }
        return -1;
    }

    public static LocaleList getDefault() {
        return defaultList;
    }

    public static LocaleList getAdjustedDefault() {
        return defaultList;
    }

    public static void setDefault(LocaleList locales) {
        if (locales != null) {
            defaultList = locales;
        }
    }

    public static LocaleList forLanguageTags(String list) {
        if (list == null || list.length() == 0) {
            return new LocaleList();
        }
        String[] tags = split(list, ',');
        Locale[] result = new Locale[tags.length];
        for (int i = 0; i < tags.length; i++) {
            result[i] = Locale.forLanguageTag(tags[i]);
        }
        return new LocaleList(result);
    }

    private static String[] split(String s, char sep) {
        int count = 1;
        for (int i = 0; i < s.length(); i++) {
            if (s.charAt(i) == sep) {
                count++;
            }
        }
        String[] parts = new String[count];
        int start = 0;
        int n = 0;
        for (int i = 0; i <= s.length(); i++) {
            if (i == s.length() || s.charAt(i) == sep) {
                parts[n++] = s.substring(start, i);
                start = i + 1;
            }
        }
        return parts;
    }

    public String toLanguageTags() {
        String out = "";
        for (int i = 0; i < locales.length; i++) {
            if (i > 0) {
                out = out + ",";
            }
            out = out + locales[i].toLanguageTag();
        }
        return out;
    }

    @Override
    public String toString() {
        return "[" + toLanguageTags() + "]";
    }

    @Override
    public boolean equals(Object other) {
        if (this == other) {
            return true;
        }
        if (!(other instanceof LocaleList)) {
            return false;
        }
        LocaleList that = (LocaleList) other;
        if (locales.length != that.locales.length) {
            return false;
        }
        for (int i = 0; i < locales.length; i++) {
            if (!locales[i].equals(that.locales[i])) {
                return false;
            }
        }
        return true;
    }

    @Override
    public int hashCode() {
        int result = 17;
        for (int i = 0; i < locales.length; i++) {
            result = result * 31 + locales[i].hashCode();
        }
        return result;
    }
}
