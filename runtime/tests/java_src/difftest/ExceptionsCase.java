public class ExceptionsCase {
    static class AppError extends Exception {
        int code;

        AppError(String msg, int code) {
            super(msg);
            this.code = code;
        }
    }

    static class SubError extends AppError {
        SubError(String msg, int code) {
            super(msg, code);
        }
    }

    static int level3(int x) throws AppError {
        if (x < 0) throw new AppError("neg", x);
        if (x == 0) throw new SubError("zero", 0);
        return 100 / x;
    }

    static int level2(int x) {
        try {
            return level3(x);
        } catch (SubError e) {
            System.out.println("sub:" + e.getMessage() + ":" + e.code);
            return -2;
        } catch (AppError e) {
            System.out.println("app:" + e.getMessage() + ":" + e.code);
            return -1;
        }
    }

    static String finallyOrder(int x) {
        StringBuilder sb = new StringBuilder();
        try {
            sb.append("try");
            if (x == 1) throw new RuntimeException("boom");
            sb.append("-ok");
        } catch (RuntimeException e) {
            sb.append("-caught:").append(e.getMessage());
        } finally {
            sb.append("-finally");
        }
        return sb.toString();
    }

    static int finallyWins() {
        try {
            return 1;
        } finally {
            System.out.println("finally-ran");
        }
    }

    static int throwFromFinally() {
        try {
            try {
                throw new IllegalStateException("inner");
            } finally {
                System.out.println("inner-finally");
            }
        } catch (IllegalStateException e) {
            System.out.println("outer:" + e.getMessage());
        }
        return 7;
    }

    public static void main(String[] args) {
        System.out.println(level2(4));
        System.out.println(level2(0));
        System.out.println(level2(-5));
        System.out.println(finallyOrder(0));
        System.out.println(finallyOrder(1));
        System.out.println(finallyWins());
        System.out.println(throwFromFinally());

        int caught = 0;
        for (int i = 0; i < 3; i++) {
            try {
                if (i == 1) throw new IllegalArgumentException("bad" + i);
                caught += i;
            } catch (IllegalArgumentException e) {
                caught += 100;
            } finally {
                caught += 1;
            }
        }
        System.out.println(caught);

        try {
            Object o = "str";
            Integer i = (Integer) o;
            System.out.println(i);
        } catch (ClassCastException e) {
            System.out.println("cce");
        }

        try {
            int[] arr = new int[3];
            arr[3] = 1;
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("aioobe");
        }

        try {
            String s = null;
            System.out.println(s.length());
        } catch (NullPointerException e) {
            System.out.println("npe");
        }

        try {
            int z = Integer.parseInt("12x");
            System.out.println(z);
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }

        try {
            System.out.println(10 / (args.length));
        } catch (ArithmeticException e) {
            System.out.println("ae");
        }

        Throwable t = new RuntimeException("wrap", new IllegalStateException("cause"));
        System.out.println(t.getMessage() + ":" + t.getCause().getMessage());
        System.out.println(t instanceof RuntimeException);
        System.out.println(new AppError("e", 3).getMessage());

        int r = 0;
        try {
            r = 5;
            throw new AppError("late", 9);
        } catch (AppError e) {
            r += e.code;
        }
        System.out.println(r);
    }
}
