package java.lang;

public class NullPointerException extends RuntimeException {
    private String detailMessage;
    public NullPointerException() {
    }
    public NullPointerException(String message) {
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
