public class BugBoxedToString {
    static class Tag {
        public String toString() {
            return "Tag#7";
        }
    }

    public static void main(String[] args) {
        Object boxed = Integer.valueOf(7);
        System.out.println(boxed);
        System.out.println("x=" + boxed);
        StringBuilder sb = new StringBuilder();
        sb.append(boxed);
        System.out.println(sb.toString());
        System.out.println(new Tag());
        Object user = new Tag();
        System.out.println("u=" + user);
    }
}
