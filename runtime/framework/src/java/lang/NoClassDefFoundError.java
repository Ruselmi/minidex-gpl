package java.lang;

public class NoClassDefFoundError extends Error {
    private String detailMessage;
    public NoClassDefFoundError() {
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
