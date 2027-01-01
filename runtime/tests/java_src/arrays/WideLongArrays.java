public class WideLongArrays {
    public static void main(String[] args) {
        long[] longs = new long[2];
        longs[0] = 5000000000L;
        longs[1] = 1234567890123L;
        System.out.println(longs[0] + longs[1]);
        System.out.println(longs[1]);
    }
}
