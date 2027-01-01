public class StringSplit {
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

    public static void main(String[] args) {
        show("comma", "a,b,c".split(","));
        show("commaL2", "a,b,c".split(",", 2));
        show("commaL1", "a,b,c".split(",", 1));
        show("commaL-1", "a,b,c".split(",", -1));
        show("trail", ",a,,b,".split(","));
        show("trailL-1", ",a,,b,".split(",", -1));
        show("trailL0", "a,b,,".split(",", 0));
        show("trailL-2", "a,b,,".split(",", -2));
        show("emptyPat", "abc".split(""));
        show("emptyStrPat", "".split(""));
        show("emptyStrComma", "".split(","));
        show("nomatch", "abc".split("x"));
        show("escDot", "a.b.c".split("\\."));
        show("classDot", "a.b.c".split("[.]"));
        show("classDotColon", "a.b:c".split("[.:]"));
        show("dotMeta", "a.b.c".split("."));
        show("digits", "a1b22c333d".split("[0-9]+"));
        show("dPlus", "a1b22c".split("\\d+"));
        show("spaces", "one  two   three".split("\\s+"));
        show("classSemi", "a;b,c".split("[;,]"));
        show("colonPlus", "a::b::c".split(":+"));
        show("classXY", "aXbYc".split("[XY]"));
        show("qmark", "a?b??c".split("\\?+"));
        show("dashPlus", "a-b--c".split("-+"));
        show("digitsL2", "a1b2c".split("\\d", 2));
        show("boo", "boo:and:foo".split("o"));
        show("booL5", "boo:and:foo".split("o", 5));
        show("booL-2", "boo:and:foo".split("o", -2));
        show("booL2", "boo:and:foo".split("o", 2));
        show("lPlus", "hello".split("l+"));
        show("l", "hello".split("l"));
        show("pipe", "a|b|c".split("\\|"));
        show("dollar", "price$1$2".split("\\$"));
        show("negClass", "a1b2c".split("[^0-9]+"));
        show("brace", "a11b1111c1d".split("1{2}"));
        show("alt", "a,b;c".split(",|;"));
        show("lazy", "a11b".split("1+?"));
        show("star", "aaab".split("a*"));
        show("caret", "a,b,c".split("^a,"));
        show("caretOnly", "a.b".split("^"));
        show("emptyPatL2", "abc".split("", 2));
        show("commaL2mid", "a,,b".split(",", 2));
        show("acyclic", "a,b".split(",", 0));
        show("spaceL2", "a  b  c".split("\\s+", 2));
        show("classEsc", "a.b[c]d".split("[\\[\\].]"));
        show("unicode", "a\u00e9b\u00e9c".split("\u00e9"));
        try {
            "abc".split(null);
            System.out.println("no-npe");
        } catch (NullPointerException e) {
            System.out.println("npe");
        }
        try {
            "abc".split(null, 2);
            System.out.println("no-npe2");
        } catch (NullPointerException e) {
            System.out.println("npe2");
        }
    }
}
