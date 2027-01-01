public class BugSimpleName {
    static class Inner {
    }

    public static void main(String[] args) {
        System.out.println(new Inner().getClass().getSimpleName());
        System.out.println(Inner.class.getSimpleName());
    }
}
