package java.lang;

public class ClassNotFoundException extends Exception {
    private String detailMessage;
    private Throwable cause;
    public ClassNotFoundException(String message, Throwable cause) {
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
