package java.lang;

public class NumberFormatException extends IllegalArgumentException {
    private String detailMessage;
    public NumberFormatException(String message) {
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
