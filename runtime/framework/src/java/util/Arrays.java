package java.util;

public class Arrays {
    private Arrays() {
    }

    public static String toString(Object[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(String.valueOf(a[i]));
        }
        sb.append(']');
        return sb.toString();
    }

    public static String toString(int[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static String toString(long[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static String toString(boolean[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static String toString(byte[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static String toString(char[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static void sort(int[] a) {
        for (int i = 1; i < a.length; i++) {
            int v = a[i];
            int j = i - 1;
            while (j >= 0 && a[j] > v) {
                a[j + 1] = a[j];
                j--;
            }
            a[j + 1] = v;
        }
    }

    public static void sort(long[] a) {
        for (int i = 1; i < a.length; i++) {
            long v = a[i];
            int j = i - 1;
            while (j >= 0 && a[j] > v) {
                a[j + 1] = a[j];
                j--;
            }
            a[j + 1] = v;
        }
    }

    @SuppressWarnings("unchecked")
    public static void sort(Object[] a) {
        for (int i = 1; i < a.length; i++) {
            Object v = a[i];
            int j = i - 1;
            while (j >= 0 && ((Comparable<Object>) a[j]).compareTo(v) > 0) {
                a[j + 1] = a[j];
                j--;
            }
            a[j + 1] = v;
        }
    }

    public static void fill(Object[] a, Object val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static void fill(int[] a, int val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static void fill(Object[] a, int fromIndex, int toIndex, Object val) {
        for (int i = fromIndex; i < toIndex; i++) {
            a[i] = val;
        }
    }

    public static void fill(int[] a, int fromIndex, int toIndex, int val) {
        for (int i = fromIndex; i < toIndex; i++) {
            a[i] = val;
        }
    }

    public static void fill(long[] a, long val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static void fill(boolean[] a, boolean val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static void fill(byte[] a, byte val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static void fill(char[] a, char val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static <T> java.util.List<T> asList(T... a) {
        ArrayList<T> list = new ArrayList<T>(a.length);
        for (int i = 0; i < a.length; i++) {
            list.add(a[i]);
        }
        return list;
    }

    public static <T> T[] copyOf(T[] original, int newLength) {
        @SuppressWarnings("unchecked")
        T[] out = (T[]) java.lang.reflect.Array.newInstance(original.getClass().getComponentType(), newLength);
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static <T> T[] copyOfRange(T[] original, int from, int to) {
        int newLength = to - from;
        if (newLength < 0) {
            throw new IllegalArgumentException(from + " > " + to);
        }
        @SuppressWarnings("unchecked")
        T[] out = (T[]) java.lang.reflect.Array.newInstance(original.getClass().getComponentType(), newLength);
        int n = original.length - from;
        if (n > newLength) {
            n = newLength;
        }
        if (n < 0) {
            n = 0;
        }
        for (int i = 0; i < n; i++) {
            out[i] = original[from + i];
        }
        return out;
    }

    public static byte[] copyOf(byte[] original, int newLength) {
        byte[] out = new byte[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static byte[] copyOfRange(byte[] original, int from, int to) {
        int newLength = to - from;
        if (newLength < 0) {
            throw new IllegalArgumentException();
        }
        byte[] out = new byte[newLength];
        int n = original.length - from;
        if (n > newLength) {
            n = newLength;
        }
        if (n < 0) {
            n = 0;
        }
        for (int i = 0; i < n; i++) {
            out[i] = original[from + i];
        }
        return out;
    }

    public static int[] copyOf(int[] original, int newLength) {
        int[] out = new int[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static int[] copyOfRange(int[] original, int from, int to) {
        int newLength = to - from;
        if (newLength < 0) {
            throw new IllegalArgumentException();
        }
        int[] out = new int[newLength];
        int n = original.length - from;
        if (n > newLength) {
            n = newLength;
        }
        if (n < 0) {
            n = 0;
        }
        for (int i = 0; i < n; i++) {
            out[i] = original[from + i];
        }
        return out;
    }

    public static long[] copyOf(long[] original, int newLength) {
        long[] out = new long[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static long[] copyOfRange(long[] original, int from, int to) {
        int newLength = to - from;
        if (newLength < 0) {
            throw new IllegalArgumentException();
        }
        long[] out = new long[newLength];
        int n = original.length - from;
        if (n > newLength) {
            n = newLength;
        }
        if (n < 0) {
            n = 0;
        }
        for (int i = 0; i < n; i++) {
            out[i] = original[from + i];
        }
        return out;
    }

    public static short[] copyOf(short[] original, int newLength) {
        short[] out = new short[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static short[] copyOfRange(short[] original, int from, int to) {
        int newLength = to - from;
        if (newLength < 0) {
            throw new IllegalArgumentException();
        }
        short[] out = new short[newLength];
        int n = original.length - from;
        if (n > newLength) {
            n = newLength;
        }
        if (n < 0) {
            n = 0;
        }
        for (int i = 0; i < n; i++) {
            out[i] = original[from + i];
        }
        return out;
    }

    public static char[] copyOf(char[] original, int newLength) {
        char[] out = new char[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static char[] copyOfRange(char[] original, int from, int to) {
        int newLength = to - from;
        if (newLength < 0) {
            throw new IllegalArgumentException();
        }
        char[] out = new char[newLength];
        int n = original.length - from;
        if (n > newLength) {
            n = newLength;
        }
        if (n < 0) {
            n = 0;
        }
        for (int i = 0; i < n; i++) {
            out[i] = original[from + i];
        }
        return out;
    }

    public static boolean[] copyOf(boolean[] original, int newLength) {
        boolean[] out = new boolean[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static boolean[] copyOfRange(boolean[] original, int from, int to) {
        int newLength = to - from;
        if (newLength < 0) {
            throw new IllegalArgumentException();
        }
        boolean[] out = new boolean[newLength];
        int n = original.length - from;
        if (n > newLength) {
            n = newLength;
        }
        if (n < 0) {
            n = 0;
        }
        for (int i = 0; i < n; i++) {
            out[i] = original[from + i];
        }
        return out;
    }

    public static float[] copyOf(float[] original, int newLength) {
        float[] out = new float[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static double[] copyOf(double[] original, int newLength) {
        double[] out = new double[newLength];
        int n = original.length < newLength ? original.length : newLength;
        for (int i = 0; i < n; i++) {
            out[i] = original[i];
        }
        return out;
    }

    public static boolean equals(Object[] a, Object[] b) {
        if (a == b) {
            return true;
        }
        if (a == null || b == null || a.length != b.length) {
            return false;
        }
        for (int i = 0; i < a.length; i++) {
            Object x = a[i];
            Object y = b[i];
            if (x == null ? y != null : !x.equals(y)) {
                return false;
            }
        }
        return true;
    }

    public static boolean equals(int[] a, int[] b) {
        if (a == b) {
            return true;
        }
        if (a == null || b == null || a.length != b.length) {
            return false;
        }
        for (int i = 0; i < a.length; i++) {
            if (a[i] != b[i]) {
                return false;
            }
        }
        return true;
    }

    public static boolean equals(byte[] a, byte[] b) {
        if (a == b) {
            return true;
        }
        if (a == null || b == null || a.length != b.length) {
            return false;
        }
        for (int i = 0; i < a.length; i++) {
            if (a[i] != b[i]) {
                return false;
            }
        }
        return true;
    }

    public static int hashCode(Object[] a) {
        if (a == null) {
            return 0;
        }
        int h = 1;
        for (int i = 0; i < a.length; i++) {
            h = 31 * h + (a[i] == null ? 0 : a[i].hashCode());
        }
        return h;
    }

    public static int hashCode(int[] a) {
        if (a == null) {
            return 0;
        }
        int h = 1;
        for (int i = 0; i < a.length; i++) {
            h = 31 * h + a[i];
        }
        return h;
    }

    @SuppressWarnings("unchecked")
    public static <T> void sort(T[] a, Comparator<? super T> c) {
        for (int i = 1; i < a.length; i++) {
            T v = a[i];
            int j = i - 1;
            while (j >= 0 && c.compare(a[j], v) > 0) {
                a[j + 1] = a[j];
                j--;
            }
            a[j + 1] = v;
        }
    }

    public static void sort(int[] a, int fromIndex, int toIndex) {
        for (int i = fromIndex + 1; i < toIndex; i++) {
            int v = a[i];
            int j = i - 1;
            while (j >= fromIndex && a[j] > v) {
                a[j + 1] = a[j];
                j--;
            }
            a[j + 1] = v;
        }
    }

    public static int binarySearch(int[] a, int key) {
        int lo = 0;
        int hi = a.length - 1;
        while (lo <= hi) {
            int mid = (lo + hi) >>> 1;
            if (a[mid] < key) {
                lo = mid + 1;
            } else if (a[mid] > key) {
                hi = mid - 1;
            } else {
                return mid;
            }
        }
        return -(lo + 1);
    }

    public static void fill(short[] a, short val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static void fill(char[] a, int fromIndex, int toIndex, char val) {
        for (int i = fromIndex; i < toIndex; i++) {
            a[i] = val;
        }
    }

    public static void fill(long[] a, int fromIndex, int toIndex, long val) {
        for (int i = fromIndex; i < toIndex; i++) {
            a[i] = val;
        }
    }

    public static void fill(byte[] a, int fromIndex, int toIndex, byte val) {
        for (int i = fromIndex; i < toIndex; i++) {
            a[i] = val;
        }
    }

    public static void fill(boolean[] a, int fromIndex, int toIndex, boolean val) {
        for (int i = fromIndex; i < toIndex; i++) {
            a[i] = val;
        }
    }

    public static void fill(double[] a, double val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static void fill(float[] a, float val) {
        for (int i = 0; i < a.length; i++) {
            a[i] = val;
        }
    }

    public static String toString(short[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static String toString(float[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static String toString(double[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(a[i]);
        }
        sb.append(']');
        return sb.toString();
    }

    public static int binarySearch(long[] p0, long p1) { return 0; }
    public static java.lang.Object[] copyOf(java.lang.Object[] p0, int p1, java.lang.Class p2) { return null; }
    public static java.lang.Object[] copyOfRange(java.lang.Object[] p0, int p1, int p2, java.lang.Class p3) { return null; }
    public static boolean deepEquals(java.lang.Object[] p0, java.lang.Object[] p1) { return false; }
    public static String deepToString(Object[] a) {
        if (a == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder();
        deepToString(a, sb, new java.util.ArrayList<Object>());
        return sb.toString();
    }

    private static void deepToString(Object[] a, StringBuilder sb, java.util.List<Object> seen) {
        if (a == null) {
            sb.append("null");
            return;
        }
        for (int i = 0; i < seen.size(); i++) {
            if (seen.get(i) == a) {
                sb.append("[...]");
                return;
            }
        }
        seen.add(a);
        sb.append('[');
        for (int i = 0; i < a.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            Object e = a[i];
            if (e == null) {
                sb.append("null");
            } else if (e instanceof Object[]) {
                deepToString((Object[]) e, sb, seen);
            } else if (e instanceof int[]) {
                sb.append(toString((int[]) e));
            } else if (e instanceof long[]) {
                sb.append(toString((long[]) e));
            } else if (e instanceof short[]) {
                sb.append(toString((short[]) e));
            } else if (e instanceof byte[]) {
                sb.append(toString((byte[]) e));
            } else if (e instanceof char[]) {
                sb.append(toString((char[]) e));
            } else if (e instanceof boolean[]) {
                sb.append(toString((boolean[]) e));
            } else if (e instanceof float[]) {
                sb.append(toString((float[]) e));
            } else if (e instanceof double[]) {
                sb.append(toString((double[]) e));
            } else {
                sb.append(e.toString());
            }
        }
        sb.append(']');
        seen.remove(seen.size() - 1);
    }
    public static boolean equals(long[] p0, long[] p1) { return false; }
    public static boolean equals(boolean[] p0, boolean[] p1) { return false; }
    public static int hashCode(byte[] p0) { return 0; }
    public static int hashCode(long[] p0) { return 0; }
    public static int hashCode(boolean[] p0) { return 0; }
    public static void sort(java.lang.Object[] p0, int p1, int p2, java.util.Comparator p3) {}
}
