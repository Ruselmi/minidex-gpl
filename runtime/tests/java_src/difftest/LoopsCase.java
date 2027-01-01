public class LoopsCase {
    public static void main(String[] args) {
        int sum = 0;
        for (int i = 0; i < 10; i++) sum += i;
        System.out.println(sum);
        int n = 0;
        while (n < 5) n++;
        System.out.println(n);
        int d = 0;
        do {
            d += 3;
        } while (d < 10);
        System.out.println(d);

        int total = 0;
        outer:
        for (int i = 0; i < 5; i++) {
            for (int j = 0; j < 5; j++) {
                if (j == 3) continue outer;
                if (i == 3 && j == 2) break outer;
                total += i * 10 + j;
            }
        }
        System.out.println(total);

        int c = 0;
        for (int i = 0; i < 4; i++) {
            if (i % 2 == 0) continue;
            for (int j = 0; j < 4; j++) {
                if (j > i) break;
                c += i * j;
            }
        }
        System.out.println(c);

        int fact = 1;
        for (int i = 2; i <= 10; i++) fact *= i;
        System.out.println(fact);

        long lsum = 0;
        for (long i = 1; i <= 1000000L; i <<= 1) lsum += i;
        System.out.println(lsum);

        int fib0 = 0, fib1 = 1;
        for (int i = 0; i < 20; i++) {
            int t = fib0 + fib1;
            fib0 = fib1;
            fib1 = t;
        }
        System.out.println(fib0 + ":" + fib1);

        int count = 0;
        for (int i = 0; i < 1000; i++) {
            if (i % 3 == 0 || i % 7 == 0) count++;
        }
        System.out.println(count);

        int[][] tri = new int[5][];
        for (int i = 0; i < 5; i++) {
            tri[i] = new int[i + 1];
            for (int j = 0; j <= i; j++) {
                tri[i][j] = (j == 0 || j == i) ? 1 : tri[i - 1][j - 1] + tri[i - 1][j];
            }
        }
        System.out.println(tri[4][2] + ":" + tri[4][4]);

        int steps = 0;
        int v = 27;
        while (v != 1) {
            if (v % 2 == 0) v /= 2; else v = 3 * v + 1;
            steps++;
        }
        System.out.println(steps);

        int x = 10;
        do {
            x--;
            if (x == 5) break;
        } while (x > 0);
        System.out.println(x);
    }
}
