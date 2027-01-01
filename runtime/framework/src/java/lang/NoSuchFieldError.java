package java.lang;

public class NoSuchFieldError extends Error {
    private String detailMessage;
    public NoSuchFieldError(String message) {
        this.detailMessage = message;
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
