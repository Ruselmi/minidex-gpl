package javax.crypto;

import java.security.Key;
import java.security.Provider;
import java.security.SecureRandom;
import java.security.spec.AlgorithmParameterSpec;

public class Cipher {
    public static final int ENCRYPT_MODE = 1;
    public static final int DECRYPT_MODE = 2;

    private byte[] iv;

    protected Cipher() {
    }

    public static Cipher getInstance(String transformation) throws java.security.NoSuchAlgorithmException {
        return new Cipher();
    }

    public static Cipher getInstance(String transformation, Provider provider) throws java.security.NoSuchAlgorithmException {
        return new Cipher();
    }

    public final int getBlockSize() {
        return 16;
    }

    public final byte[] getIV() {
        return iv;
    }

    public final void init(int opmode, Key key) {
    }

    public final void init(int opmode, Key key, SecureRandom random) {
    }

    public final void init(int opmode, Key key, AlgorithmParameterSpec params) {
    }

    public final void updateAAD(byte[] src) {
    }

    public final byte[] doFinal() {
        return new byte[0];
    }

    public final byte[] doFinal(byte[] input) {
        return new byte[0];
    }

    public final byte[] doFinal(byte[] input, int inputOffset, int inputLen) {
        return new byte[0];
    }

    public final int doFinal(byte[] input, int inputOffset, int inputLen, byte[] output, int outputOffset) {
        return 0;
    }
}
