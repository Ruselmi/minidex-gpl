package droiduin.security;

import java.security.AlgorithmParameters;
import java.security.InvalidAlgorithmParameterException;
import java.security.InvalidKeyException;
import java.security.Key;
import java.security.NoSuchAlgorithmException;
import java.security.NoSuchProviderException;
import java.security.Provider;
import java.security.SecureRandom;
import java.security.spec.AlgorithmParameterSpec;
import javax.crypto.BadPaddingException;
import javax.crypto.Cipher;
import javax.crypto.CipherSpi;
import javax.crypto.IllegalBlockSizeException;
import javax.crypto.NoSuchPaddingException;
import javax.crypto.SecretKey;
import javax.crypto.ShortBufferException;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * Ciphers Android's Conscrypt offers under names or parameters the JDK's refuse, each over the
 * JDK's own cipher. Listed before SunJCE, so {@code Cipher.getInstance} resolves these names to
 * it.
 *
 * <ul>
 *   <li>{@code AES/GCM/NoPadding} (and {@code AES_128}, {@code AES_256}) also takes its nonce
 *       as an {@link IvParameterSpec}, as Conscrypt does (with a 128-bit tag). The JDK's
 *       refuses anything but a {@link GCMParameterSpec} ("AlgorithmParameterSpec not of
 *       GCMParameterSpec"), and apps written for Android pass the plain IV (microG encrypts
 *       its proof-of-origin tokens that way).
 *   <li>{@code PKCS7Padding} is Conscrypt's alias of {@code PKCS5Padding} for AES (ECB, CBC)
 *       and DESede (CBC), which the JDK does not know (game SDKs decrypt their settings with
 *       {@code AES/ECB/PKCS7Padding}).
 *   <li>Any secret key whose material has a valid size will do, whatever algorithm it names:
 *       Conscrypt never looks at that, the JDK's ciphers do ("Wrong algorithm: AES or Rijndael
 *       required"; Supercell's games name their key after the transformation). Under the names
 *       the JDK has too, only such keys come here. A {@code Cipher} first used with a properly
 *       named key stays the JDK's, and then still refuses one that isn't.
 * </ul>
 *
 * <p>Reference: Conscrypt {@code OpenSSLAeadCipher.engineInitInternal},
 * {@code OpenSSLCipher.checkAndSetEncodedKey} and
 * {@code OpenSSLProvider} (the {@code PKCS7Padding} aliases) @ android-15.0.0_r36.
 */
public final class CipherProvider extends Provider {
    /** Conscrypt's tag length for a nonce given without one. */
    private static final int DEFAULT_TAG_BITS = 128;

    /** Made by the JDK's provider list ({@code META-INF/droiduin/java.security}). */
    @droiduin.Internal
    public CipherProvider() {
        super("DroiduinCiphers", "1.0", "Ciphers under Android's names and parameters");
        for (String transformation : new String[] {
                "AES/GCM/NoPadding", "AES_128/GCM/NoPadding", "AES_256/GCM/NoPadding"}) {
            cipher(transformation, transformation);
        }
        for (String alg : new String[] {"AES/ECB/", "AES/CBC/", "DESEDE/CBC/"}) {
            cipher(alg + "PKCS7Padding", alg + "PKCS5Padding");
        }
        for (String transformation : new String[] {
                "AES/ECB/NoPadding", "AES/ECB/PKCS5Padding", "AES/CBC/NoPadding",
                "AES/CBC/PKCS5Padding", "AES/CTR/NoPadding", "DESEDE/CBC/NoPadding",
                "DESEDE/CBC/PKCS5Padding"}) {
            cipher(transformation, transformation);
        }
    }

    /** The JDK's key algorithm for {@code transformation}. */
    private static String algorithm(String transformation) {
        return transformation.startsWith("AES") ? "AES" : "DESede";
    }

    /** Whether {@code key} is one the JDK's {@code algorithm} cipher takes by its name. */
    private static boolean named(Key key, String algorithm) {
        String name = key.getAlgorithm();
        return algorithm.equalsIgnoreCase(name) || (algorithm.equalsIgnoreCase("AES")
                ? "Rijndael".equalsIgnoreCase(name) : "TripleDES".equalsIgnoreCase(name));
    }

    /**
     * Cipher {@code transformation}, over the JDK's {@code jdkTransformation}. Where both are
     * the same it is only for keys the JDK's refuses by their name: {@code Cipher.init} passes
     * it over for the others, which go to SunJCE directly.
     */
    private void cipher(String transformation, String jdkTransformation) {
        putService(new Service(this, "Cipher", transformation, Spi.class.getName(), null, null) {
            @Override
            public Object newInstance(Object constructorParameter)
                    throws NoSuchAlgorithmException {
                return new Spi(transformation, jdkTransformation);
            }

            @Override
            public boolean supportsParameter(Object key) {
                return !transformation.equals(jdkTransformation)
                        || transformation.contains("/GCM/")
                        || key instanceof SecretKey secret && secret.getEncoded() != null
                                && !named(secret, algorithm(transformation));
            }
        });
    }

    private static final class Spi extends CipherSpi {
        private final Cipher jdk;
        private final String algorithm;
        /** The transformation's mode and padding, as asked for. */
        private final String mode;
        private final String padding;

        Spi(String transformation, String jdkTransformation) throws NoSuchAlgorithmException {
            try {
                jdk = Cipher.getInstance(jdkTransformation, "SunJCE");
            } catch (NoSuchProviderException | NoSuchPaddingException e) {
                throw new NoSuchAlgorithmException(transformation, e);
            }
            String[] parts = transformation.split("/");
            algorithm = algorithm(transformation);
            mode = parts[1];
            padding = parts[2];
        }

        /** {@code key} under the name the JDK's cipher wants. */
        private Key key(Key key) {
            if (!(key instanceof SecretKey) || named(key, algorithm)) {
                return key;
            }
            byte[] encoded = key.getEncoded();
            return encoded == null || encoded.length == 0 ? key
                    : new SecretKeySpec(encoded, algorithm);
        }

        // The service is the whole transformation: the mode and padding are never set apart.
        @Override
        protected void engineSetMode(String mode) throws NoSuchAlgorithmException {
            if (!this.mode.equalsIgnoreCase(mode)) {
                throw new NoSuchAlgorithmException(mode);
            }
        }

        @Override
        protected void engineSetPadding(String padding) throws NoSuchPaddingException {
            if (!this.padding.equalsIgnoreCase(padding)) {
                throw new NoSuchPaddingException(padding);
            }
        }

        @Override
        protected int engineGetBlockSize() {
            return jdk.getBlockSize();
        }

        @Override
        protected int engineGetOutputSize(int inputLen) {
            return jdk.getOutputSize(inputLen);
        }

        @Override
        protected byte[] engineGetIV() {
            return jdk.getIV();
        }

        @Override
        protected AlgorithmParameters engineGetParameters() {
            return jdk.getParameters();
        }

        @Override
        protected int engineGetKeySize(Key key) throws InvalidKeyException {
            byte[] encoded = key.getEncoded();
            if (encoded == null) {
                throw new InvalidKeyException("key has no encoding");
            }
            return encoded.length * 8;
        }

        @Override
        protected void engineInit(int opmode, Key key, SecureRandom random)
                throws InvalidKeyException {
            jdk.init(opmode, key(key), random);
        }

        @Override
        protected void engineInit(int opmode, Key key, AlgorithmParameterSpec params,
                SecureRandom random) throws InvalidKeyException,
                InvalidAlgorithmParameterException {
            if (params instanceof IvParameterSpec iv && mode.equals("GCM")) {
                params = new GCMParameterSpec(DEFAULT_TAG_BITS, iv.getIV());
            }
            jdk.init(opmode, key(key), params, random);
        }

        @Override
        protected void engineInit(int opmode, Key key, AlgorithmParameters params,
                SecureRandom random) throws InvalidKeyException,
                InvalidAlgorithmParameterException {
            jdk.init(opmode, key(key), params, random);
        }

        @Override
        protected void engineUpdateAAD(byte[] src, int offset, int len) {
            jdk.updateAAD(src, offset, len);
        }

        @Override
        protected void engineUpdateAAD(java.nio.ByteBuffer src) {
            jdk.updateAAD(src);
        }

        @Override
        protected byte[] engineUpdate(byte[] input, int inputOffset, int inputLen) {
            return jdk.update(input, inputOffset, inputLen);
        }

        @Override
        protected int engineUpdate(byte[] input, int inputOffset, int inputLen, byte[] output,
                int outputOffset) throws ShortBufferException {
            return jdk.update(input, inputOffset, inputLen, output, outputOffset);
        }

        @Override
        protected int engineUpdate(java.nio.ByteBuffer input, java.nio.ByteBuffer output)
                throws ShortBufferException {
            return jdk.update(input, output);
        }

        @Override
        protected byte[] engineDoFinal(byte[] input, int inputOffset, int inputLen)
                throws IllegalBlockSizeException, BadPaddingException {
            return input == null ? jdk.doFinal() : jdk.doFinal(input, inputOffset, inputLen);
        }

        @Override
        protected int engineDoFinal(byte[] input, int inputOffset, int inputLen, byte[] output,
                int outputOffset) throws ShortBufferException, IllegalBlockSizeException,
                BadPaddingException {
            return input == null ? jdk.doFinal(output, outputOffset)
                    : jdk.doFinal(input, inputOffset, inputLen, output, outputOffset);
        }

        @Override
        protected int engineDoFinal(java.nio.ByteBuffer input, java.nio.ByteBuffer output)
                throws ShortBufferException, IllegalBlockSizeException, BadPaddingException {
            return jdk.doFinal(input, output);
        }

        @Override
        protected byte[] engineWrap(Key key) throws IllegalBlockSizeException,
                InvalidKeyException {
            return jdk.wrap(key);
        }

        @Override
        protected Key engineUnwrap(byte[] wrappedKey, String wrappedKeyAlgorithm,
                int wrappedKeyType) throws InvalidKeyException, NoSuchAlgorithmException {
            return jdk.unwrap(wrappedKey, wrappedKeyAlgorithm, wrappedKeyType);
        }
    }
}
