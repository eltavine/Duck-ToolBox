// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import java.security.GeneralSecurityException;
import java.util.Arrays;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * AOSP SSAID computation: HMAC-SHA256 over the signing-certificate bytes,
 * rendered as the first 64 bits in lowercase hexadecimal.
 *
 * <p>Kept free of Android imports so the contract can be checked on a host JVM
 * against the Rust golden vectors.
 */
final class Ssaid {
    private Ssaid() {}

    /** Concatenates certificates with AOSP's 4-byte big-endian length prefix. */
    static byte[] material(byte[][] certificates) {
        int length = 0;
        for (byte[] certificate : certificates) length += 4 + certificate.length;
        byte[] output = new byte[length];
        int offset = 0;
        for (byte[] certificate : certificates) {
            output[offset++] = (byte) (certificate.length >>> 24);
            output[offset++] = (byte) (certificate.length >>> 16);
            output[offset++] = (byte) (certificate.length >>> 8);
            output[offset++] = (byte) certificate.length;
            System.arraycopy(certificate, 0, output, offset, certificate.length);
            offset += certificate.length;
        }
        return output;
    }

    static String compute(byte[] key, byte[] material) throws GeneralSecurityException {
        Mac mac = Mac.getInstance("HmacSHA256");
        mac.init(new SecretKeySpec(key, "HmacSHA256"));
        byte[] digest = mac.doFinal(material);
        return hexLower(Arrays.copyOf(digest, 8));
    }

    private static String hexLower(byte[] value) {
        char[] text = new char[value.length * 2];
        for (int index = 0; index < value.length; index++) {
            int byteValue = value[index] & 0xff;
            text[index * 2] = Character.forDigit(byteValue >>> 4, 16);
            text[index * 2 + 1] = Character.forDigit(byteValue & 0x0f, 16);
        }
        return new String(text);
    }
}
