package com.example.hostauth;

import android.app.Activity;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyInfo;
import android.security.keystore.KeyProperties;
import android.util.Log;

import java.security.KeyPairGenerator;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.Signature;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.SecretKeyFactory;

/**
 * Keystore keys that need the user's authentication: "timed", for a minute after one, and
 * "per use", each operation its own through a BiometricPrompt.CryptoObject. Logs (tag
 * "HostAuthKeys") how each step went: ok, or the exception and its causes.
 */
final class Keys {
    private static final String TAG = "HostAuthKeys";
    private static final String STORE = "AndroidKeyStore";
    private static final int TYPES =
            KeyProperties.AUTH_DEVICE_CREDENTIAL | KeyProperties.AUTH_BIOMETRIC_STRONG;

    private static boolean created;

    private Keys() {
    }

    private interface Step {
        String run() throws Exception;
    }

    private static boolean log(String what, Step step) {
        try {
            Log.d(TAG, what + " " + step.run());
            return true;
        } catch (Exception e) {
            StringBuilder names = new StringBuilder(e.getClass().getSimpleName());
            for (Throwable c = e.getCause(); c != null; c = c.getCause()) {
                names.append(" < ").append(c.getClass().getSimpleName());
            }
            Log.d(TAG, what + " " + names);
            return false;
        }
    }

    /** Creates the keys and tries them before any authentication. */
    static void create() {
        created = create("timed", 60) & create("per use", 0);
        if (created) {
            useTimed("before");
            log("per use before", () -> new String(cipher("per use").doFinal(new byte[4])));
        }
    }

    private static boolean create(String alias, int seconds) {
        try {
            KeyGenerator g = KeyGenerator.getInstance("AES", STORE);
            g.init(new KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setUserAuthenticationRequired(true)
                    .setUserAuthenticationParameters(seconds, TYPES).build());
            SecretKey key = g.generateKey();
            KeyInfo info = (KeyInfo) SecretKeyFactory.getInstance("AES", STORE)
                    .getKeySpec(key, KeyInfo.class);
            Log.d(TAG, alias + " created " + info.isUserAuthenticationRequired() + " "
                    + info.getUserAuthenticationValidityDurationSeconds());
            return true;
        } catch (Exception e) {
            Log.d(TAG, alias + " refused " + e.getCause().getClass().getSimpleName());
            return false;
        }
    }

    private static Cipher cipher(String alias) throws Exception {
        KeyStore store = KeyStore.getInstance(STORE);
        store.load(null);
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE, store.getKey(alias, null));
        return cipher;
    }

    static void useTimed(String when) {
        log("timed " + when, () -> {
            cipher("timed").doFinal(new byte[4]);
            return "ok";
        });
    }

    /** Signs through a prompt, once with its authentication and once more without. */
    static void usePerUse(Activity activity, Runnable done) {
        if (!created) {
            done.run();
            return;
        }
        log("per use after another authentication",
                () -> new String(cipher("per use").doFinal(new byte[4])));
        final Signature signature;
        final java.security.PublicKey publicKey;
        try {
            KeyPairGenerator g = KeyPairGenerator.getInstance("EC", STORE);
            g.initialize(new KeyGenParameterSpec.Builder("signer", KeyProperties.PURPOSE_SIGN)
                    .setDigests(KeyProperties.DIGEST_SHA256)
                    .setUserAuthenticationRequired(true)
                    .setUserAuthenticationParameters(0, TYPES).build());
            java.security.KeyPair pair = g.generateKeyPair();
            publicKey = pair.getPublic();
            PrivateKey key = pair.getPrivate();
            signature = Signature.getInstance("SHA256withECDSA");
            signature.initSign(key);
        } catch (Exception e) {
            Log.d(TAG, "signer failed " + e);
            done.run();
            return;
        }
        new BiometricPrompt.Builder(activity).setTitle("Sign")
                .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG
                        | BiometricManager.Authenticators.DEVICE_CREDENTIAL)
                .build()
                .authenticate(new BiometricPrompt.CryptoObject(signature),
                        new CancellationSignal(), activity.getMainExecutor(),
                        new BiometricPrompt.AuthenticationCallback() {
            @Override
            public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result) {
                Log.d(TAG, "prompt succeeded " + result.getAuthenticationType());
                log("per use authenticated", () -> {
                    Signature s = result.getCryptoObject().getSignature();
                    s.update(new byte[4]);
                    byte[] signed = s.sign();
                    Signature verifier = Signature.getInstance("SHA256withECDSA");
                    verifier.initVerify(publicKey);
                    verifier.update(new byte[4]);
                    return verifier.verify(signed) ? "ok" : "bad signature";
                });
                log("per use again", () -> new String(signature.sign()));
                done.run();
            }

            @Override
            public void onAuthenticationError(int code, CharSequence message) {
                Log.d(TAG, "prompt failed " + code + " " + message);
                done.run();
            }
        });
    }
}
