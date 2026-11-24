// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * HMAC-driven values for surfaces whose platform identifier has no fixed
 * byte format. Kept free of Android imports so the arithmetic can be checked
 * on a host JVM.
 */
final class Ids {
    private Ids() {}

    static byte[] digest(byte[] key, String material) {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(key, "HmacSHA256"));
            return mac.doFinal(material.getBytes(StandardCharsets.UTF_8));
        } catch (GeneralSecurityException error) {
            throw new IllegalStateException("HmacSHA256 unavailable", error);
        }
    }

    /** Locally administered unicast MAC, matching Android's randomized Wi-Fi style. */
    static byte[] mac(byte[] key, String material) {
        byte[] value = java.util.Arrays.copyOf(digest(key, material), 6);
        value[0] = (byte) ((value[0] & 0xfc) | 0x02);
        return value;
    }

    static String macText(byte[] value) {
        StringBuilder text = new StringBuilder(17);
        for (int index = 0; index < value.length; index++) {
            if (index > 0) text.append(':');
            text.append(Character.forDigit((value[index] >>> 4) & 0x0f, 16));
            text.append(Character.forDigit(value[index] & 0x0f, 16));
        }
        return text.toString();
    }

    /** Non-zero, non-negative sensor id; AOSP avoids 0 and -1 as sentinels. */
    static int sensorId(byte[] key, String material) {
        byte[] value = digest(key, material);
        int id = ((value[0] & 0xff) << 24)
                | ((value[1] & 0xff) << 16)
                | ((value[2] & 0xff) << 8)
                | (value[3] & 0xff);
        if (id == 0) return 1;
        if (id == -1) return -2;
        return id;
    }

    /** Four-hex-digit hyphenated volume UUID, e.g. 1A2B-3C4D. */
    static String volumeUuid(byte[] key, String material) {
        byte[] value = digest(key, material);
        return String.format(
                java.util.Locale.ROOT,
                "%02X%02X-%02X%02X",
                value[0] & 0xff, value[1] & 0xff, value[2] & 0xff, value[3] & 0xff);
    }

    /** Sixteen lowercase hex characters, the shape used by MediaStore version strings. */
    static String hex16(byte[] key, String material) {
        byte[] value = digest(key, material);
        StringBuilder text = new StringBuilder(16);
        for (int index = 0; index < 8; index++) {
            text.append(Character.forDigit((value[index] >>> 4) & 0x0f, 16));
            text.append(Character.forDigit(value[index] & 0x0f, 16));
        }
        return text.toString();
    }

    static long positiveLong(byte[] key, String material) {
        byte[] value = digest(key, material);
        long result = 0;
        for (int index = 0; index < 8; index++) {
            result = (result << 8) | (value[index] & 0xffL);
        }
        result &= Long.MAX_VALUE;
        return result == 0 ? 1 : result;
    }
}
