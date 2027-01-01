public class LambdaDemo {
    private static int base = 100;

    public static void main(String[] args) {
        Op add = (a, b) -> a + b;
        Op mul = (a, b) -> a * b;
        int k = 10;
        Op addK = (a, b) -> a + b + k;

        System.out.println("sum=" + add.apply(3, 4));
        System.out.println("mul=" + mul.apply(3, 4));
        System.out.println("capture=" + addK.apply(1, 2));
        System.out.println("field=" + ((Op) (a, b) -> a + b + base).apply(1, 2));
        System.out.println("staticref=" + ((Op) LambdaDemo::sub).apply(9, 4));
    }

    private static int sub(int a, int b) {
        return a - b;
    }
}
