package javax.crypto;

import java.security.Key;
import java.security.Provider;

public class Mac {
    protected Mac() {
    }

    public static Mac getInstance(String algorithm) throws java.security.NoSuchAlgorithmException {
        return new Mac();
    }

    public static Mac getInstance(String algorithm, Provider provider) throws java.security.NoSuchAlgorithmException {
        return new Mac();
    }

    public final void init(Key key) {
    }

    public final void update(byte[] input) {
    }

    public final byte[] doFinal() {
        return new byte[0];
    }
}
