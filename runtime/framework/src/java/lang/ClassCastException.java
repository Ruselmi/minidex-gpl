package java.lang;

public class ClassCastException extends RuntimeException {
    private String detailMessage;
    public ClassCastException() {
    }
    public ClassCastException(String message) {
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
