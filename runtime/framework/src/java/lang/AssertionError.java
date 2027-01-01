package java.lang;

public class AssertionError extends Error {
    private String detailMessage;
    public AssertionError() {
    }
    public AssertionError(Object detailMessage) {
        if (detailMessage != null) {
            this.detailMessage = String.valueOf(detailMessage);
        }
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
