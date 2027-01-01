package java.lang;

public class ArrayIndexOutOfBoundsException extends RuntimeException {
    private String detailMessage;
    public ArrayIndexOutOfBoundsException() {
    }
    public ArrayIndexOutOfBoundsException(String message) {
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
