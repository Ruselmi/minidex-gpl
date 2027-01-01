package java.lang;

public class SecurityException extends RuntimeException {
    private String detailMessage;
    private Throwable cause;
    public SecurityException(String message) {
        this.detailMessage = message;
    }
    public SecurityException(String message, Throwable cause) {
        this.detailMessage = message;
        this.cause = cause;
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
