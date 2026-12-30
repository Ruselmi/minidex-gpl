package droiduin.security;

import android.security.keystore.UserNotAuthenticatedException;

import java.nio.ByteBuffer;
import java.security.AlgorithmParameters;
import java.security.InvalidAlgorithmParameterException;
import java.security.InvalidKeyException;
import java.security.InvalidParameterException;
import java.security.Key;
import java.security.NoSuchAlgorithmException;
import java.security.PrivateKey;
import java.security.ProviderException;
import java.security.PublicKey;
import java.security.Signature;
import java.security.SignatureException;
import java.security.SignatureSpi;
import java.security.spec.AlgorithmParameterSpec;

import javax.crypto.Mac;
import javax.crypto.MacSpi;

/**
 * Signatures and MACs with keys that need user authentication ({@link AuthBoundKey}): the JDK's,
 * behind a {@link UserAuth.Gate}. ({@link CipherProvider}'s cipher has one too.) An
 * unauthenticated use fails as in AOSP's {@code AndroidKeyStoreSignatureSpiBase} and
 * {@code AndroidKeyStoreHmacSpi}: these methods can't throw {@link UserNotAuthenticatedException}
 * itself, so it is the cause of the exception they declare.
 */
final class AuthBoundCrypto {
    private AuthBoundCrypto() {
    }

    static final class Sign extends SignatureSpi {
        private final Signature jdk;
        private final UserAuth.Gate gate = new UserAuth.Gate();

        Sign(String algorithm) throws NoSuchAlgorithmException {
            jdk = Signature.getInstance(algorithm);
        }

        @Override
        protected void engineInitVerify(PublicKey key) throws InvalidKeyException {
            gate.begin(key);
            jdk.initVerify(key);
        }

        @Override
        protected void engineInitSign(PrivateKey key) throws InvalidKeyException {
            PrivateKey material = (PrivateKey) gate.begin(key);
            if (appRandom != null) {
                jdk.initSign(material, appRandom);
            } else {
                jdk.initSign(material);
            }
        }

        private void check() throws SignatureException {
            try {
                gate.check();
            } catch (UserNotAuthenticatedException e) {
                throw new SignatureException(e);
            }
        }

        @Override
        protected void engineUpdate(byte b) throws SignatureException {
            check();
            jdk.update(b);
        }

        @Override
        protected void engineUpdate(byte[] b, int off, int len) throws SignatureException {
            check();
            jdk.update(b, off, len);
        }

        @Override
        protected void engineUpdate(ByteBuffer input) {
            try {
                check();
                jdk.update(input);
            } catch (SignatureException e) {
                throw new ProviderException("update() failed", e); // as SignatureSpi
            }
        }

        @Override
        protected byte[] engineSign() throws SignatureException {
            check();
            try {
                return jdk.sign();
            } finally {
                gate.end();
            }
        }

        @Override
        protected boolean engineVerify(byte[] signature) throws SignatureException {
            return jdk.verify(signature);
        }

        @Override
        protected void engineSetParameter(AlgorithmParameterSpec params)
                throws InvalidAlgorithmParameterException {
            jdk.setParameter(params);
        }

        @Override
        protected AlgorithmParameters engineGetParameters() {
            gate.answer();
            return jdk.getParameters();
        }

        @Deprecated
        @Override
        protected void engineSetParameter(String param, Object value) {
            throw new InvalidParameterException(param);
        }

        @Deprecated
        @Override
        protected Object engineGetParameter(String param) {
            throw new InvalidParameterException(param);
        }
    }

    static final class Hmac extends MacSpi {
        private final Mac jdk;
        private final UserAuth.Gate gate = new UserAuth.Gate();

        Hmac(String algorithm) throws NoSuchAlgorithmException {
            jdk = Mac.getInstance(algorithm);
        }

        @Override
        protected int engineGetMacLength() {
            gate.answer();
            return jdk.getMacLength();
        }

        @Override
        protected void engineInit(Key key, AlgorithmParameterSpec params)
                throws InvalidKeyException, InvalidAlgorithmParameterException {
            jdk.init(gate.begin(key), params);
        }

        private void check() {
            try {
                gate.check();
            } catch (UserNotAuthenticatedException e) {
                throw new ProviderException("Keystore operation failed", e);
            }
        }

        @Override
        protected void engineUpdate(byte input) {
            check();
            jdk.update(input);
        }

        @Override
        protected void engineUpdate(byte[] input, int offset, int len) {
            check();
            jdk.update(input, offset, len);
        }

        @Override
        protected byte[] engineDoFinal() {
            check();
            try {
                return jdk.doFinal();
            } finally {
                gate.end();
            }
        }

        /** Also called by {@code Mac.doFinal}; drops the operation, as AOSP's. */
        @Override
        protected void engineReset() {
            gate.end();
            jdk.reset();
        }
    }
}
