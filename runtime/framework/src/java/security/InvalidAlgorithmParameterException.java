package java.security;

public class InvalidAlgorithmParameterException extends GeneralSecurityException {
    private String detailMessage;
    public InvalidAlgorithmParameterException(String message) {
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
