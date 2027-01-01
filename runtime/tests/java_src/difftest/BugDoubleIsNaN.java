public class BugDoubleIsNaN {
    public static void main(String[] args) {
        double nan = 0.0 / 0.0;
        System.out.println(Double.isNaN(nan));
        System.out.println(Double.isInfinite(1.0 / 0.0));
        System.out.println(Float.isNaN(Float.NaN));
    }
}
