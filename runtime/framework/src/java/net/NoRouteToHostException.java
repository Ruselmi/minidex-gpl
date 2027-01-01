package java.net;

public class NoRouteToHostException extends java.io.IOException {
    private String detailMessage;
    public NoRouteToHostException(String message) {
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
