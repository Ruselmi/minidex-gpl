package java.net;

public class MalformedURLException extends java.io.IOException {
    private String detailMessage;
    public MalformedURLException(String message) {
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
