import java.lang.reflect.Array;

public class ReflectArray {
    public static void main(String[] args) {
        Class intClass = int[].class.getComponentType();
        Class longClass = long[].class.getComponentType();
        Class booleanClass = boolean[].class.getComponentType();

        int[][] rect = (int[][]) Array.newInstance(intClass, new int[] {2, 3});
        System.out.println(rect.length);
        System.out.println(rect[0].length);
        System.out.println(Array.getLength(rect));
        System.out.println(Array.getLength(rect[1]));
        rect[1][2] = 9;
        System.out.println(rect[1][2]);
        System.out.println(rect[0][2]);

        String[][] names = new String[2][3];
        System.out.println(names.length);
        System.out.println(names[0].length);
        System.out.println(names[0][1] == null);
        names[0][1] = "ab";
        System.out.println(names[0][1]);
        System.out.println(names[1][1] == null);

        System.out.println(rect.getClass().getName());
        System.out.println(names.getClass().getName());
        System.out.println(int[].class.getName());
        System.out.println(String.class.getName());
        System.out.println(rect.getClass().getSimpleName());
        System.out.println(names.getClass().getSimpleName());
        System.out.println(String.class.getSimpleName());
        System.out.println(intClass.getName());
        System.out.println(intClass.getSimpleName());
        System.out.println(rect.getClass().getComponentType().getName());

        System.out.println(rect.getClass().isArray());
        System.out.println(String.class.isArray());
        System.out.println(intClass.isPrimitive());
        System.out.println(String.class.isPrimitive());

        int[] flat = (int[]) Array.newInstance(intClass, 4);
        flat[2] = 7;
        System.out.println(flat.length);
        System.out.println(flat[2]);
        String[] strs = (String[]) Array.newInstance(String.class, 2);
        strs[1] = "z";
        System.out.println(strs.length);
        System.out.println(strs[0] == null);
        System.out.println(strs[1]);
        int[][][] g = (int[][][]) Array.newInstance(int[].class, 2, 3);
        System.out.println(g.length);
        System.out.println(g[0].length);
        System.out.println(g[0][0] == null);
        System.out.println(g.getClass().getName());
        long[][] longs = (long[][]) Array.newInstance(longClass, new int[] {2, 2});
        longs[0][1] = 5L;
        System.out.println(longs[0][1]);
        System.out.println(longs[1][0]);
        boolean[][] flags = (boolean[][]) Array.newInstance(booleanClass, new int[] {2, 2});
        flags[1][1] = true;
        System.out.println(flags[1][1]);
        System.out.println(flags[0][1]);
    }
}
