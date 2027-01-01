package java.lang;

public class UnsupportedOperationException extends RuntimeException {
    private String detailMessage;
    public UnsupportedOperationException() {
    }
    public UnsupportedOperationException(String message) {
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
