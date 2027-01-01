public class BugExceptionMessage {
    public static void main(String[] args) {
        try {
            int z = 1 / 0;
            System.out.println(z);
        } catch (ArithmeticException e) {
            System.out.println("msg=" + e.getMessage());
        }
        try {
            int[] a = new int[2];
            a[5] = 1;
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("aioobe=" + e.getMessage());
        }
        try {
            Object o = null;
            o.toString();
        } catch (NullPointerException e) {
            System.out.println("npe=" + e.getMessage());
        }
    }
}
