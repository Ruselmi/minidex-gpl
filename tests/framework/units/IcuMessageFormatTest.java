import android.icu.text.MessageFormat;
import android.icu.text.PluralFormat;
import android.icu.text.PluralRules;
import android.icu.text.SelectFormat;
import android.icu.util.ULocale;

import java.util.Date;
import java.util.Locale;
import java.util.Map;

/** ICU message patterns: arguments, plural, selectordinal and select, and the plural rules. */
public class IcuMessageFormatTest {
    static void eq(Object want, Object got, String what) {
        if (!java.util.Objects.equals(want, got)) {
            throw new AssertionError(what + ": want " + want + ", got " + got);
        }
    }

    static String format(Locale locale, String pattern, Object... args) {
        return new MessageFormat(pattern, locale).format(args);
    }

    public static void main(String[] args) throws Exception {
        String tasks = "{count, plural, =0 {No tasks} one {# task} other {# tasks}} for {name}";
        MessageFormat named = new MessageFormat(tasks, Locale.US);
        eq("No tasks for Ann", named.format(Map.of("count", 0, "name", "Ann")), "=0");
        eq("1 task for Ann", named.format(Map.of("count", 1, "name", "Ann")), "one");
        eq("1,234 tasks for Ann", named.format(Map.of("count", 1234, "name", "Ann")), "other");
        eq(java.util.Set.of("count", "name"), named.getArgumentNames(), "names");
        eq(true, named.usesNamedArguments(), "named");
        eq(tasks, named.toPattern(), "toPattern");

        eq("You and 2 others", format(Locale.US,
                "{0, plural, offset:1 =1 {Just you} one {You and # other} other {You and # others}}",
                3), "offset");
        eq("22nd", format(Locale.US,
                "{0, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}", 22), "ordinal");
        eq("she", format(Locale.US, "{0, select, female {she} male {he} other {they}}", "female"),
                "select");
        eq("It's {literal} 50%", format(Locale.US, "It''s '{literal}' {0, number, percent}", 0.5),
                "quotes, percent");
        eq("5 файлов, 2 файла, 21 файл", format(new Locale("ru"),
                "{0, plural, one {# файл} few {# файла} many {# файлов} other {# файла}}, "
                + "{1, plural, one {# файл} few {# файла} many {# файлов} other {# файла}}, "
                + "{2, plural, one {# файл} few {# файла} many {# файлов} other {# файла}}",
                5, 2, 21), "Russian");
        eq("1.234,5", format(Locale.GERMANY, "{0, number}", 1234.5), "German number");
        eq("2026", format(Locale.US, "{0,date,yyyy}", new Date(1798761600000L - 86400000L * 30)),
                "date pattern");
        eq("a b", MessageFormat.format("{0} {1}", "a", "b"), "static format");

        eq("3 dogs", new PluralFormat(ULocale.US, "one {# dog} other {# dogs}").format(3),
                "PluralFormat");
        eq("x", new SelectFormat("a {x} other {y}").format("a"), "SelectFormat");

        PluralRules en = PluralRules.forLocale(Locale.US);
        eq("one", en.select(1), "en 1");
        eq("other", en.select(1.5), "en 1.5");
        eq(1.0, en.getUniqueKeywordValue("one"), "en unique");
        eq("few", PluralRules.forLocale(new Locale("pl")).select(3), "pl 3");
        eq("many", PluralRules.forLocale(new Locale("ar", "EG")).select(11), "ar_EG 11");
        eq("other", PluralRules.forLocale(new Locale("vi")).select(1), "vi 1");
        eq("other", PluralRules.forLocale(new Locale("xx")).select(1), "unknown language");
        eq("two", PluralRules.createRules("two: n is 2; few: n mod 10 in 3..4").select(2), "custom");
        for (ULocale l : ULocale.getAvailableLocales()) {
            for (PluralRules.PluralType t : PluralRules.PluralType.values()) {
                PluralRules r = PluralRules.forLocale(l, t);
                for (String k : r.getKeywords()) {
                    for (double d : r.getSamples(k)) {
                        eq(k, r.select(d), l + " " + t + " " + d);
                    }
                }
            }
        }
        System.out.println("ok icu message format");
    }
}
