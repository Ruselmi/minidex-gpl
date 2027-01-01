package java.util;

public final class Locale {
    public static final Locale US = new Locale("en", "US");
    public static final Locale ENGLISH = new Locale("en", "");
    public static final Locale ROOT = new Locale("", "");
    public static final Locale CHINA = new Locale("zh", "CN");
    public static final Locale CHINESE = new Locale("zh", "");

    private final String language;
    private final String country;

    public Locale(String language) {
        this(language, "");
    }

    public Locale(String language, String country) {
        this.language = language == null ? "" : language;
        this.country = country == null ? "" : country;
    }

    public Locale(String language, String country, String variant) {
        this(language, country);
    }

    public static Locale getDefault() {
        return US;
    }

    public static Locale forLanguageTag(String tag) {
        if (tag == null || tag.length() == 0) {
            return ROOT;
        }
        int dash = tag.indexOf('-');
        if (dash < 0) {
            return new Locale(tag, "");
        }
        return new Locale(tag.substring(0, dash), tag.substring(dash + 1));
    }

    public String getLanguage() {
        return language;
    }

    public String getCountry() {
        return country;
    }

    public String getISO3Language() {
        return language;
    }

    public String getISO3Country() {
        return country;
    }

    public String getDisplayName() {
        return toString();
    }

    public String getDisplayLanguage() {
        return language;
    }

    public String getDisplayCountry() {
        return country;
    }

    public String toLanguageTag() {
        if (country.length() == 0) {
            return language;
        }
        return language + "-" + country;
    }

    public String toString() {
        if (country.length() == 0) {
            return language;
        }
        return language + "_" + country;
    }

    public boolean equals(Object o) {
        if (!(o instanceof Locale)) {
            return false;
        }
        Locale l = (Locale) o;
        return language.equals(l.language) && country.equals(l.country);
    }

    public int hashCode() {
        return language.hashCode() * 31 + country.hashCode();
    }

    public java.lang.Object clone() { return null; }
    public static java.util.Locale getDefault(java.util.Locale.Category p0) { return null; }
    public static java.lang.String[] getISOLanguages() { return null; }
    public java.lang.String getScript() { return null; }
    public static void setDefault(java.util.Locale p0) {}
    public static class Category {
    }
}
