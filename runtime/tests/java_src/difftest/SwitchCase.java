public class SwitchCase {
    static int dense(int x) {
        switch (x) {
            case 0: return 10;
            case 1: return 11;
            case 2: return 12;
            case 3: return 13;
            case 4: return 14;
            default: return -1;
        }
    }

    static int sparse(int x) {
        switch (x) {
            case -1000: return 1;
            case 7: return 2;
            case 100000: return 3;
            default: return 0;
        }
    }

    static int fall(int x) {
        int r = 0;
        switch (x) {
            case 1: r += 1;
            case 2: r += 2; break;
            case 3: r += 4;
            default: r += 8;
        }
        return r;
    }

    static String strSwitch(String s) {
        switch (s) {
            case "alpha": return "A";
            case "beta": return "B";
            case "gamma": return "G";
            default: return "?";
        }
    }

    static int charSwitch(char c) {
        switch (c) {
            case 'a': return 1;
            case 'b': return 2;
            case 'z': return 26;
            default: return -1;
        }
    }

    public static void main(String[] args) {
        for (int i = -1; i <= 5; i++) {
            System.out.print(dense(i) + " ");
        }
        System.out.println();
        int[] probes = {-1001, -1000, 0, 7, 8, 100000, 100001};
        for (int p : probes) System.out.print(sparse(p) + " ");
        System.out.println();
        for (int i = 0; i <= 4; i++) System.out.print(fall(i) + " ");
        System.out.println();
        String[] names = {"alpha", "beta", "gamma", "delta", "ALPHA", null};
        for (String n : names) {
            try {
                System.out.print(strSwitch(n) + " ");
            } catch (NullPointerException e) {
                System.out.print("npe ");
            }
        }
        System.out.println();
        for (char c : new char[] {'a', 'b', 'm', 'z'}) {
            System.out.print(charSwitch(c) + " ");
        }
        System.out.println();
        int x = 0;
        switch (x) {
            case 0:
                x += 5;
            case 1:
                x += 10;
                break;
            default:
                x = 99;
        }
        System.out.println("fallthrough=" + x);
    }
}
