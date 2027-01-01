import java.util.Arrays;

public class ArraysCase {
    static int sumGrid(int[][] g) {
        int s = 0;
        for (int[] row : g) {
            for (int v : row) s += v;
        }
        return s;
    }

    public static void main(String[] args) {
        int[] a = {5, 1, 9, 3, 7};
        System.out.println(a.length);
        System.out.println(a[0] + "," + a[4]);
        a[2] = -1;
        System.out.println(Arrays.toString(a));
        Arrays.sort(a);
        System.out.println(Arrays.toString(a));
        int[] b = Arrays.copyOf(a, 7);
        System.out.println(Arrays.toString(b) + ":" + b.length);
        int[] c = Arrays.copyOfRange(a, 1, 4);
        System.out.println(Arrays.toString(c));
        System.out.println(Arrays.equals(a, new int[] {-1, 1, 3, 5, 7}));
        Arrays.fill(b, 2);
        System.out.println(Arrays.toString(b));

        int[] src = {1, 2, 3, 4, 5};
        int[] dst = new int[5];
        System.arraycopy(src, 1, dst, 0, 3);
        System.out.println(Arrays.toString(dst));
        System.arraycopy(src, 0, src, 1, 4);
        System.out.println(Arrays.toString(src));

        int[][] grid = new int[3][4];
        for (int i = 0; i < grid.length; i++) {
            for (int j = 0; j < grid[i].length; j++) {
                grid[i][j] = i * 10 + j;
            }
        }
        System.out.println(sumGrid(grid));
        int flat = 0;
        for (int i = 0; i < grid.length; i++) {
            for (int j = 0; j < grid[i].length; j++) flat = flat * 31 + grid[i][j];
        }
        System.out.println(flat);
        int[][] jag = new int[3][];
        jag[0] = new int[] {1};
        jag[1] = new int[] {2, 3};
        jag[2] = new int[] {4, 5, 6};
        System.out.println(sumGrid(jag) + ":" + jag[2].length);

        String[] names = {"zed", "amy", "bob"};
        Arrays.sort(names);
        System.out.println(Arrays.toString(names));
        char[] cs = {'j', 'a', 'v', 'a'};
        System.out.println(String.valueOf(cs) + ":" + cs.length);
        boolean[] flags = new boolean[3];
        flags[1] = true;
        System.out.println(Arrays.toString(flags));
        long[] ls = {1L, -2L};
        System.out.println(Arrays.toString(ls));

        int[] clone = a.clone();
        clone[0] = 99;
        System.out.println(a[0] + ":" + clone[0]);
        Object[] objs = new Object[2];
        objs[0] = "hi";
        objs[1] = Integer.valueOf(5);
        Integer oi = (Integer) objs[1];
        System.out.println(objs[0] + ":" + oi.intValue());
        int total = 0;
        for (int v : a) total += v;
        System.out.println(total);

        try {
            int x = a[-1];
            System.out.println(x);
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("aioobe");
        }
        try {
            int[] z = null;
            System.out.println(z.length);
        } catch (NullPointerException e) {
            System.out.println("npe");
        }
    }
}
