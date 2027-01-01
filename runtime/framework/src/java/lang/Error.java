package java.lang;

public class Error extends Throwable {
    private String detailMessage;
    private Throwable cause;
    public Error() {
    }

    public Error(String message) {
        this.detailMessage = message;
    }

    public Error(String message, Throwable cause) {
        this.detailMessage = message;
        this.cause = cause;
    }
    public Error(Throwable cause) {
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
