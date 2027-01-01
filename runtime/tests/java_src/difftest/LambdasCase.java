import java.util.ArrayList;
import java.util.List;
import java.util.function.Function;
import java.util.function.Predicate;
import java.util.function.Supplier;

public class LambdasCase {
    interface Tri {
        int f(int a, int b, int c);
    }

    interface StrFn {
        String apply(String x);
    }

    static int twice(int x) {
        return x * 2;
    }

    static int add(int a, int b) {
        return a + b;
    }

    public static void main(String[] args) {
        Tri add3 = (a, b, c) -> a + b + c;
        System.out.println(add3.f(1, 2, 3));

        int k = 10;
        Tri cap = (a, b, c) -> a + b * c + k;
        System.out.println(cap.f(2, 3, 4));

        Function<Integer, Integer> sq = x -> x * x;
        int sq9 = sq.apply(9);
        System.out.println(sq9);
        Function<Integer, Integer> plus = x -> x + 5;
        int chained = sq.andThen(plus).apply(3);
        System.out.println(chained);
        int composedVal = sq.compose(plus).apply(3);
        System.out.println(composedVal);

        Predicate<String> empty = s -> s.isEmpty();
        Predicate<String> longPred = s -> s.length() > 3;
        System.out.println(empty.test(""));
        System.out.println(empty.negate().test(""));
        System.out.println(empty.or(longPred).test("hello"));
        System.out.println(empty.and(longPred).test("hello"));

        Supplier<String> sup = () -> "made:" + k;
        System.out.println(sup.get());

        StrFn rev = s -> {
            StringBuilder sb = new StringBuilder();
            for (int i = s.length() - 1; i >= 0; i--) sb.append(s.charAt(i));
            return sb.toString();
        };
        System.out.println(rev.apply("abcdef"));

        Function<Integer, Integer> ref = LambdasCase::twice;
        int refVal = ref.apply(21);
        System.out.println(refVal);
        Tri addRef = (a, b, c) -> add(add(a, b), c);
        System.out.println(addRef.f(4, 5, 6));

        List<Integer> xs = new ArrayList<>();
        xs.add(1);
        xs.add(2);
        xs.add(3);
        int acc = 0;
        for (Integer x : xs) {
            acc += sq.apply(x);
        }
        System.out.println(acc);

        Function<Integer, Function<Integer, Integer>> curried = a -> b -> a * 10 + b;
        int curriedVal = curried.apply(3).apply(7);
        System.out.println(curriedVal);

        Runnable r = () -> System.out.println("run-once");
        r.run();
        r.run();

        final int[] holder = {5};
        Supplier<Integer> getter = () -> holder[0]++;
        int g1 = getter.get();
        int g2 = getter.get();
        System.out.println(g1 + ":" + g2 + ":" + holder[0]);

        Tri composed = (a, b, c) -> {
            int t = a * b;
            if (t > 10) return t - c;
            return t + c;
        };
        System.out.println(composed.f(4, 5, 7) + ":" + composed.f(2, 3, 7));
    }
}
