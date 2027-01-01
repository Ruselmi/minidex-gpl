public class BugStringCharCtor {
    public static void main(String[] args) {
        String s = new String(new char[] {'d', 'e', 'x'});
        System.out.println(s);
        System.out.println(s.length());
    }
}
