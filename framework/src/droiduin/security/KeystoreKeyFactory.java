package droiduin.security;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyInfo;

import java.security.GeneralSecurityException;
import java.security.InvalidKeyException;
import java.security.Key;
import java.security.KeyFactory;
import java.security.KeyFactorySpi;
import java.security.PrivateKey;
import java.security.PublicKey;
import java.security.spec.InvalidKeySpecException;
import java.security.spec.KeySpec;

import javax.crypto.SecretKey;
import javax.crypto.SecretKeyFactorySpi;

/**
 * {@code KeyFactory} and {@code SecretKeyFactory} of the {@code AndroidKeyStore} provider: how
 * apps read the {@link KeyInfo} of a key in the store. As on Android they neither create keys
 * nor export the material of private and secret keys. The store's keys are plain JCA keys (but
 * see {@link AuthBoundKey}), so one is recognized by finding it in the store.
 */
final class KeystoreKeyFactory {
    private KeystoreKeyFactory() {
    }

    private static KeyInfo info(Key key) throws InvalidKeySpecException {
        KeyInfo info = Keystore.get().info(key);
        if (info == null) {
            throw new InvalidKeySpecException("Unsupported key type: " + key.getClass().getName()
                    + ". Only keys in the Android Keystore are supported");
        }
        return info;
    }

    /** RSA and EC keys. */
    static final class Pair extends KeyFactorySpi {
        @Override
        protected <T extends KeySpec> T engineGetKeySpec(Key key, Class<T> spec)
                throws InvalidKeySpecException {
            if (key == null) throw new InvalidKeySpecException("key == null");
            if (spec == null) throw new InvalidKeySpecException("keySpecClass == null");
            if (key instanceof PublicKey) {
                if (KeyInfo.class.equals(spec)) {
                    throw new InvalidKeySpecException(
                            "KeyInfo can be obtained only for Android Keystore private keys");
                }
                try {
                    // By name: any other provider's factory, never this one again.
                    return KeyFactory.getInstance(key.getAlgorithm(),
                            "RSA".equals(key.getAlgorithm()) ? "SunRsaSign" : "SunEC")
                            .getKeySpec(key, spec);
                } catch (InvalidKeySpecException e) {
                    throw e;
                } catch (GeneralSecurityException e) {
                    throw new InvalidKeySpecException(e);
                }
            }
            if (!KeyInfo.class.equals(spec)) {
                throw new InvalidKeySpecException("Key material export of Android Keystore "
                        + "private keys is not supported: " + spec.getName());
            }
            return spec.cast(info(key));
        }

        private static InvalidKeySpecException noImport() {
            return new InvalidKeySpecException("To generate a key pair in Android Keystore, use "
                    + "KeyPairGenerator initialized with " + KeyGenParameterSpec.class.getName());
        }

        @Override
        protected PrivateKey engineGeneratePrivate(KeySpec spec) throws InvalidKeySpecException {
            throw noImport();
        }

        @Override
        protected PublicKey engineGeneratePublic(KeySpec spec) throws InvalidKeySpecException {
            throw noImport();
        }

        @Override
        protected Key engineTranslateKey(Key key) throws InvalidKeyException {
            if (key == null) throw new InvalidKeyException("key == null");
            if (Keystore.get().info(key) == null) {
                throw new InvalidKeyException(
                        "To import a key into Android Keystore, use KeyStore.setEntry");
            }
            return key;
        }
    }

    /** AES and HMAC keys. */
    static final class Secret extends SecretKeyFactorySpi {
        @Override
        protected KeySpec engineGetKeySpec(SecretKey key, Class<?> spec)
                throws InvalidKeySpecException {
            if (spec == null) throw new InvalidKeySpecException("keySpecClass == null");
            if (key == null) throw new InvalidKeySpecException("key == null");
            if (!KeyInfo.class.equals(spec)) {
                throw new InvalidKeySpecException("Key material export of Android KeyStore keys "
                        + "is not supported: " + spec.getName());
            }
            return info(key);
        }

        @Override
        protected SecretKey engineGenerateSecret(KeySpec spec) throws InvalidKeySpecException {
            throw new InvalidKeySpecException("To generate secret key in Android Keystore, use "
                    + "KeyGenerator initialized with " + KeyGenParameterSpec.class.getName());
        }

        @Override
        protected SecretKey engineTranslateKey(SecretKey key) throws InvalidKeyException {
            if (key == null) throw new InvalidKeyException("key == null");
            if (Keystore.get().info(key) == null) {
                throw new InvalidKeyException(
                        "To import a secret key into Android Keystore, use KeyStore.setEntry");
            }
            return key;
        }
    }
}
