package java.nio.channels.spi;

public class AbstractInterruptibleChannel {
    public void close() {}
    public boolean isOpen() { return false; }
}
