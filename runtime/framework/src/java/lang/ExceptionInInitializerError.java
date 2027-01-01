package java.lang;

public class ExceptionInInitializerError extends Error {
    private String detailMessage;
    private Throwable cause;
    public ExceptionInInitializerError(Throwable cause) {
        this.cause = cause;
        this.detailMessage = cause == null ? null : cause.toString();
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
