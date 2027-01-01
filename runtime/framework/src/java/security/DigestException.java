package java.security;

public class DigestException extends GeneralSecurityException {
    private String detailMessage;
    private Throwable cause;
    public DigestException(String message) {
        this.detailMessage = message;
    }
    public DigestException(String message, Throwable cause) {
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
