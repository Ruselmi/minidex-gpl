package java.security;

public class PrivilegedActionException extends Exception {
    private Exception exception;

    public PrivilegedActionException(Exception exception) {
        super(exception == null ? null : exception.toString());
        this.exception = exception;
    }

    public Exception getException() {
        return exception;
    }
}
