import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.regex.PatternSyntaxException;

public class RegexLite {
    static void show(String label, String[] parts) {
        StringBuilder sb = new StringBuilder();
        sb.append(label).append(" n=").append(parts.length).append(" [");
        for (int i = 0; i < parts.length; i++) {
            if (i > 0) sb.append('|');
            sb.append('<').append(parts[i]).append('>');
        }
        sb.append(']');
        System.out.println(sb.toString());
    }

    static String grp(Matcher m, int i) {
        String g = m.group(i);
        return g == null ? "null" : "<" + g + ">";
    }

    static void finds(String label, String regex, String input) {
        Matcher m = Pattern.compile(regex).matcher(input);
        StringBuilder sb = new StringBuilder();
        sb.append(label).append(" g=").append(m.groupCount()).append(" ");
        while (m.find()) {
            sb.append('[').append(m.start()).append(',').append(m.end()).append(':')
              .append(m.group()).append(']');
        }
        sb.append(" done");
        System.out.println(sb.toString());
    }

    public static void main(String[] args) {
        Pattern p = Pattern.compile("a+b");
        System.out.println("patt=" + p.pattern());
        Matcher m = p.matcher("aaab");
        System.out.println("matches=" + m.matches());
        System.out.println("grp0=" + m.group() + " s=" + m.start() + " e=" + m.end());
        System.out.println("m2=" + p.matcher("aaabc").matches());

        Pattern pg = Pattern.compile("(\\w+)-(\\d+)");
        Matcher mg = pg.matcher("abc-123");
        System.out.println("gmatches=" + mg.matches() + " gc=" + mg.groupCount());
        System.out.println("g0=" + mg.group() + " g1=" + grp(mg, 1) + " g2=" + grp(mg, 2));
        System.out.println("s1=" + mg.start(1) + " e1=" + mg.end(1) + " s2=" + mg.start(2) + " e2=" + mg.end(2));

        Matcher mu = Pattern.compile("(a)|(b)").matcher("a");
        System.out.println("um=" + mu.matches() + " u1=" + grp(mu, 1) + " u2=" + grp(mu, 2));
        System.out.println("us1=" + mu.start(1) + " us2=" + mu.start(2) + " ue2=" + mu.end(2));

        Matcher mnc = Pattern.compile("(?:ab)(c)").matcher("abc");
        System.out.println("nc=" + mnc.matches() + " ncg=" + mnc.groupCount() + " nc1=" + mnc.group(1));

        finds("f1", "\\d+", "a12b345c6");
        finds("f2", "[a-z]+", "abc DEF ghi");
        finds("f3", "^a", "aab");
        finds("f4", "a*", "baaac");
        finds("f5", "x", "abc");
        finds("f6", "", "ab");

        Matcher mr = Pattern.compile("\\d+").matcher("a11b22c33");
        System.out.println("rf1=" + mr.find() + " " + mr.group() + " " + mr.start() + "-" + mr.end());
        System.out.println("rf2=" + mr.find() + " " + mr.group());
        mr.reset();
        System.out.println("rr1=" + mr.find() + " " + mr.group() + " " + mr.start());
        mr.reset("zz999");
        System.out.println("rr2=" + mr.find() + " " + mr.group() + " " + mr.start());

        Matcher mf = Pattern.compile("\\d+").matcher("abc");
        System.out.println("mf=" + mf.find());
        try {
            mf.group();
            System.out.println("nogroup-exc");
        } catch (IllegalStateException e) {
            System.out.println("no-group");
        }
        try {
            mf.start();
            System.out.println("nostart-exc");
        } catch (IllegalStateException e) {
            System.out.println("no-start");
        }
        Matcher mi = Pattern.compile("(a)").matcher("a");
        mi.matches();
        try {
            mi.group(2);
            System.out.println("noioob-exc");
        } catch (IndexOutOfBoundsException e) {
            System.out.println("group-oob");
        }

        System.out.println("pm1=" + Pattern.matches("a.c", "abc"));
        System.out.println("pm2=" + Pattern.matches("a.c", "a\nc"));
        System.out.println("pm3=" + Pattern.matches("(\\d+)", "123"));
        System.out.println("dotall=" + Pattern.compile("a.c", Pattern.DOTALL).matcher("a\nc").matches());
        System.out.println("ci1=" + Pattern.compile("hello", Pattern.CASE_INSENSITIVE).matcher("HeLLo").matches());
        System.out.println("ci2=" + Pattern.compile("[a-c]+", Pattern.CASE_INSENSITIVE).matcher("AbC").matches());
        Matcher mci = Pattern.compile("(x+)", Pattern.CASE_INSENSITIVE).matcher("Xx");
        System.out.println("ci3=" + mci.matches() + " " + mci.group(1));
        Matcher mm = Pattern.compile("^b", Pattern.MULTILINE).matcher("a\nb");
        boolean mmf = mm.find();
        System.out.println("ml1=" + mmf + " " + (mmf ? mm.start() : -1));
        Matcher ml2 = Pattern.compile("^b").matcher("a\nb");
        System.out.println("ml2=" + ml2.find());
        Matcher ml3 = Pattern.compile("a$", Pattern.MULTILINE).matcher("a\nb");
        System.out.println("ml3=" + ml3.find() + " " + ml3.start() + "-" + ml3.end());
        System.out.println("lit1=" + Pattern.compile("a.b", Pattern.LITERAL).matcher("a.b").matches());
        System.out.println("lit2=" + Pattern.compile("a.b", Pattern.LITERAL).matcher("axb").matches());
        System.out.println("com1=" + Pattern.compile("a b # c\n c", Pattern.COMMENTS).matcher("abc").matches());
        System.out.println("flagmix=" + Pattern.compile("^A.B$", Pattern.CASE_INSENSITIVE | Pattern.DOTALL).matcher("a\nb").matches());
        System.out.println("patflag=" + Pattern.compile("a+", Pattern.CASE_INSENSITIVE).pattern());

        System.out.println("quote=" + Pattern.quote("a.b[c]"));
        System.out.println("quote2=" + Pattern.quote("x\\Ey"));
        System.out.println("qmatch=" + Pattern.matches(Pattern.quote("a.b[c]"), "a.b[c]"));
        System.out.println("qmatch2=" + Pattern.matches(Pattern.quote("a.b[c]"), "axb[c]"));

        show("ps1", Pattern.compile("[,;]").split("a,b;c"));
        show("ps2", Pattern.compile("[,;]").split("a,b;c", 2));
        show("ps3", Pattern.compile("[,;]").split("a,b;c", -1));
        show("ps4", Pattern.compile("o").split("boo:and:foo"));
        show("ps5", Pattern.compile("o").split("boo:and:foo", 5));
        show("ps6", Pattern.compile(",").split(""));

        System.out.println("sm1=" + "abc123".matches("[a-z]+\\d+"));
        System.out.println("sm2=" + "abc".matches("\\d+"));
        System.out.println("sm3=" + "abc".matches("b"));

        System.out.println("ra1=" + "a1b22c333".replaceAll("\\d+", "#"));
        System.out.println("ra2=" + "abc-123".replaceAll("(\\w+)-(\\d+)", "$2/$1"));
        System.out.println("ra3=" + "price".replaceAll("price", "\\$5"));
        System.out.println("ra4=" + "ab".replaceAll("(a)|(b)", "[$1$2]"));
        System.out.println("ra5=" + "aaa".replaceAll("a*", "-"));
        System.out.println("ra6=" + "a.b".replaceAll("\\.", "!"));
        System.out.println("ra7=" + "abc".replaceAll("b", "$0$0"));
        System.out.println("rf1=" + "a1b2c3".replaceFirst("\\d", "#"));
        System.out.println("rf2=" + "abc-123".replaceFirst("(\\w+)-(\\d+)", "$2/$1"));
        System.out.println("rf3=" + "abc".replaceFirst("z", "!"));
        System.out.println("rf4=" + "aaa".replaceFirst("a*", "-"));

        try {
            "abc".replaceAll("b", "$9");
            System.out.println("badgroup-exc");
        } catch (IndexOutOfBoundsException e) {
            System.out.println("bad-group");
        }
        try {
            Pattern.compile("(");
            System.out.println("badpat-exc");
        } catch (PatternSyntaxException e) {
            System.out.println("bad-pattern");
        }
        try {
            Pattern.compile("*");
            System.out.println("badpat2-exc");
        } catch (PatternSyntaxException e) {
            System.out.println("bad-pattern2");
        }
        try {
            "abc".matches("(");
            System.out.println("badstrpat-exc");
        } catch (PatternSyntaxException e) {
            System.out.println("bad-str-pattern");
        }
        try {
            Pattern.compile(null);
            System.out.println("nullpat-exc");
        } catch (NullPointerException e) {
            System.out.println("null-pattern");
        }
        try {
            Pattern.quote(null);
            System.out.println("nullquote-exc");
        } catch (NullPointerException e) {
            System.out.println("null-quote");
        }
        try {
            Pattern.compile("a").matcher(null);
            System.out.println("nullmatcher-exc");
        } catch (NullPointerException e) {
            System.out.println("null-matcher");
        }
        try {
            "abc".matches(null);
            System.out.println("nullmatches-exc");
        } catch (NullPointerException e) {
            System.out.println("null-matches");
        }
        try {
            "abc".replaceAll(null, "x");
            System.out.println("nullra-exc");
        } catch (NullPointerException e) {
            System.out.println("null-replaceall");
        }
        try {
            Pattern.compile("a").split(null);
            System.out.println("nullsplit-exc");
        } catch (NullPointerException e) {
            System.out.println("null-split");
        }
    }
}
