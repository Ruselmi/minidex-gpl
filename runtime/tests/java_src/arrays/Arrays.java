public class Arrays {
    static int[] staticInts = {10, 20, 30};
    int[] instanceInts;
    String[] names;

    static int sum(int[] a) {
        int s = 0;
        for (int i = 0; i < a.length; i++) {
            s += a[i];
        }
        return s;
    }

    static long sumLongs(long[] a) {
        long s = 0;
        for (int i = 0; i < a.length; i++) {
            s += a[i];
        }
        return s;
    }

    static int[] makeInts() {
        return new int[] {2, 4, 6, 8, 10};
    }

    static String[] makeNames() {
        return new String[] {"alpha", "beta", "gamma"};
    }

    static int[][] makeGrid() {
        int[][] g = new int[2][];
        g[0] = new int[] {1, 2};
        g[1] = new int[] {3, 4, 5};
        return g;
    }

    int[] echo(int[] in) {
        return in;
    }

    public static void main(String[] args) {
        int[] ints = new int[4];
        System.out.println(ints.length);
        System.out.println(ints[0]);
        System.out.println(ints[3]);
        ints[0] = 7;
        ints[1] = -3;
        ints[2] = 100;
        ints[3] = 42;
        System.out.println(sum(ints));

        int[] copy = new int[4];
        System.arraycopy(ints, 1, copy, 0, 2);
        System.out.println(copy[0]);
        System.out.println(copy[1]);
        System.out.println(copy[2]);

        int[] overlap = new int[] {1, 2, 3, 4};
        System.arraycopy(overlap, 0, overlap, 1, 3);
        System.out.println(overlap[0] + "," + overlap[1] + "," + overlap[2] + "," + overlap[3]);

        long[] longs = new long[3];
        System.out.println(longs.length);
        System.out.println(longs[0]);
        longs[0] = 50000L;
        longs[1] = -7L;
        longs[2] = 123456L;
        System.out.println(sumLongs(longs));
        System.out.println(longs[2]);

        byte[] bytes = new byte[4];
        System.out.println(bytes.length);
        System.out.println(bytes[0]);
        bytes[0] = (byte) 127;
        bytes[1] = (byte) 128;
        bytes[2] = (byte) -1;
        System.out.println(bytes[0]);
        System.out.println(bytes[1]);
        System.out.println(bytes[2]);
        System.out.println(bytes[3]);

        char[] chars = new char[3];
        System.out.println(chars.length);
        System.out.println((int) chars[0]);
        chars[0] = 'A';
        chars[1] = '\u00e9';
        chars[2] = (char) 65535;
        System.out.println(chars[0]);
        System.out.println((int) chars[1]);
        System.out.println((int) chars[2]);

        boolean[] bools = new boolean[3];
        System.out.println(bools.length);
        System.out.println(bools[0]);
        bools[0] = true;
        bools[2] = true;
        System.out.println(bools[0]);
        System.out.println(bools[1]);
        System.out.println(bools[2]);

        String[] names = new String[2];
        System.out.println(names.length);
        System.out.println(names[0] == null);
        names[0] = "x";
        names[1] = "yz";
        System.out.println(names[0] + "-" + names[1]);

        String[] made = makeNames();
        System.out.println(made.length);
        System.out.println(made[0] + "-" + made[1] + "-" + made[2]);

        Object[] objs = new Object[3];
        System.out.println(objs[0] == null);
        objs[0] = "str";
        objs[1] = made;
        objs[2] = ints;
        System.out.println(objs[0]);
        System.out.println(((int[]) objs[2])[1]);
        System.out.println(((String[]) objs[1])[2]);

        String[] copyNames = new String[3];
        System.arraycopy(made, 0, copyNames, 0, 3);
        System.out.println(copyNames[1]);

        int[][] grid = new int[2][];
        System.out.println(grid.length);
        System.out.println(grid[0] == null);
        grid[0] = new int[] {1, 2};
        grid[1] = new int[] {3, 4, 5};
        System.out.println(grid[0].length);
        System.out.println(grid[1].length);
        System.out.println(grid[1][2]);
        int total = 0;
        for (int i = 0; i < grid.length; i++) {
            for (int j = 0; j < grid[i].length; j++) {
                total += grid[i][j];
            }
        }
        System.out.println(total);

        int[][] fromHelper = makeGrid();
        System.out.println(fromHelper[1][1]);

        System.out.println(staticInts.length);
        System.out.println(staticInts[1]);

        Arrays holder = new Arrays();
        holder.instanceInts = new int[] {9, 8};
        holder.names = makeNames();
        System.out.println(holder.instanceInts[0] + holder.instanceInts[1]);
        System.out.println(holder.names[2]);
        System.out.println(holder.echo(holder.instanceInts)[1]);

        int[] ret = makeInts();
        System.out.println(ret.length);
        System.out.println(sum(ret));
        System.out.println(sum(new int[] {1, 2, 3}));
    }
}
