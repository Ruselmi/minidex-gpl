public class RectArrays {
    public static void main(String[] args) {
        int[][] rect = new int[2][3];
        System.out.println(rect.length);
        System.out.println(rect[0].length);
        System.out.println(rect[1][2]);
        rect[1][2] = 9;
        System.out.println(rect[1][2]);
    }
}
