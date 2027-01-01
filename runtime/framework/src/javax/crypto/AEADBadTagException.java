package javax.crypto;

public class AEADBadTagException extends java.security.GeneralSecurityException {
    private String detailMessage;
    public AEADBadTagException(String message) {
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
