package java.security;

public interface Key {
    default byte[] getEncoded() { return null; }
}
