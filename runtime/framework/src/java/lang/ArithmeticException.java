package java.lang;

public class ArithmeticException extends RuntimeException {
    private String detailMessage;
    public ArithmeticException(String message) {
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
