import java.util.regex.Pattern;

public class NativesToString {
    static class Tag {
        int value;

        Tag(int value) {
            this.value = value;
        }

        @Override
        public String toString() {
            return "Tag#" + value;
        }
    }

    static class Plain {
    }

    static final class Cs implements CharSequence {
        private final String s;

        Cs(String s) {
            this.s = s;
        }

        public int length() {
            return s.length();
        }

        public char charAt(int i) {
            return s.charAt(i);
        }

        public CharSequence subSequence(int start, int end) {
            return s.substring(start, end);
        }

        @Override
        public String toString() {
            return s;
        }
    }

    public static void main(String[] args) {
        Tag t = new Tag(7);
        System.out.println(String.format("%s", t));
        System.out.println(String.format("[%s] [%s] [%s]", t, "str", null));
        System.out.println(String.format("%s %s", Integer.valueOf(42), Long.valueOf(9000000000L)));
        System.out.println(String.format("%.3s", t));
        System.out.println(String.join("-", "a", "b", "c"));
        System.out.println(String.join(",", new Cs("x"), new Cs("y"), new Cs("z")));
        System.out.println(String.join(",", new Cs("x"), null));
        System.out.println(String.valueOf(t));
        System.out.println(String.valueOf(Integer.valueOf(42)));
        StringBuilder sb = new StringBuilder();
        sb.append(t).append('/').append("s").append('/').append(Integer.valueOf(5));
        sb.append((CharSequence) new Cs("end"));
        System.out.println(sb.toString());
        System.out.println(Pattern.matches("[a-z]+", new Cs("abc")));
        System.out.println(new Plain().toString().startsWith("NativesToString$Plain@"));
    }
}
