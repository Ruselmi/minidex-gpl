public class BugDoubleFormat {
    public static void main(String[] args) {
        System.out.println(1.0e7);
        System.out.println(0.0001);
        System.out.println(0.001);
        System.out.println(1.23456789012345E20);
        System.out.println(1.0e7f);
        System.out.println(Double.toString(1.0e7));
        System.out.println(1.0e-4 + 0.0);
    }
}
