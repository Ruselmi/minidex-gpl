package java.security;

public class InvalidKeyException extends GeneralSecurityException {
    private String detailMessage;
    public InvalidKeyException(String message) {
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
