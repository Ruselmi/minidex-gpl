package java.util.concurrent;

public class ExecutionException extends Exception {
    public ExecutionException(String message) {
        super(message);
    }

    public ExecutionException(Throwable cause) {
        super(cause == null ? null : String.valueOf(cause));
    }

    public ExecutionException(String message, Throwable cause) {
        super(message);
    }
}
