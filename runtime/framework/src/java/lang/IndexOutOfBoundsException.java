package java.lang;

public class IndexOutOfBoundsException extends RuntimeException {
    private String detailMessage;
    public IndexOutOfBoundsException() {
    }
    public IndexOutOfBoundsException(String message) {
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
