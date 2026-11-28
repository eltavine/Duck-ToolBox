// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.util.Arrays;
import java.util.Locale;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * Pure-Java HMAC, format, carrier-prefix and User-Agent helpers shared by the
 * runtime hooks and verified on a host JVM without Android framework imports.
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
        byte[] value = Arrays.copyOf(digest(key, material), 6);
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

    /** Non-zero, non-negative-one sensor id; AOSP reserves 0 and -1 as sentinels. */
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
                Locale.ROOT,
                "%02X%02X-%02X%02X",
                value[0] & 0xff, value[1] & 0xff, value[2] & 0xff, value[3] & 0xff);
    }

    /** Sixteen lowercase hex characters, matching MediaStore version strings. */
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

    /** Standard Luhn check digit for a numeric payload excluding the check digit. */
    static int luhnCheckDigit(String payload) {
        int sum = 0;
        boolean dbl = true;
        for (int index = payload.length() - 1; index >= 0; index--) {
            int digit = payload.charAt(index) - '0';
            if (dbl) {
                digit *= 2;
                if (digit > 9) digit -= 9;
            }
            sum += digit;
            dbl = !dbl;
        }
        return (10 - (sum % 10)) % 10;
    }

    /**
     * Produces a 15-digit IMSI that keeps the real SIM's MCC+MNC prefix when
     * carrier preservation is active, replacing only the MSIN subscriber digits
     * with the deterministic derived digits so getSubscriberId() agrees with
     * getSimOperator() and getSimCountryIso().
     */
    static String carrierImsi(String original, String derived, String simOperator,
                              boolean preservePrefix) {
        if (!preservePrefix || original == null || derived == null
            || original.length() != 15 || derived.length() != 15
            || !isDigits(original) || !isDigits(derived)) {
            return derived;
        }
        int prefixLen;
        if (simOperator != null && (simOperator.length() == 5 || simOperator.length() == 6)
            && isDigits(simOperator) && original.startsWith(simOperator)) {
            prefixLen = simOperator.length();
        } else {
            prefixLen = isThreeDigitMncMcc(original.substring(0, 3)) ? 6 : 5;
        }
        String candidate = original.substring(0, prefixLen) + derived.substring(prefixLen);
        if (candidate.equals(original)) {
            int last = (candidate.charAt(14) - '0' + 1) % 10;
            candidate = candidate.substring(0, 14) + last;
        }
        return candidate;
    }

    /**
     * Produces a Luhn-valid 19- or 20-digit ICCID preserving the original
     * length and telecom MII+CC+IIN prefix (first 6 digits starting with "89")
     * when carrier preservation is active, replacing all subscriber digits.
     */
    static String carrierIccid(String original, String derived, boolean preservePrefix) {
        if (!preservePrefix || original == null || derived == null
            || original.length() < 19 || original.length() > 20
            || !original.startsWith("89") || !isDigits(original)
            || derived.length() < 19 || !isDigits(derived)) {
            return derived;
        }
        int targetLen = original.length();
        int prefixLen = 6;
        int payloadLen = targetLen - 1;
        String body = derived.substring(prefixLen, payloadLen);
        String payload = original.substring(0, prefixLen) + body;
        String candidate = payload + luhnCheckDigit(payload);
        if (candidate.equals(original)) {
            int bumped = (payload.charAt(payloadLen - 1) - '0' + 1) % 10;
            payload = payload.substring(0, payloadLen - 1) + bumped;
            candidate = payload + luhnCheckDigit(payload);
        }
        return candidate;
    }

    /** Rewrites the IMSI portion of a 3GPP TS 23.003 NAI while keeping the realm. */
    static String rewriteNai(String original, String imsi) {
        if (original == null || imsi == null || imsi.isEmpty()) return original;
        int at = original.indexOf('@');
        if (at <= 0) return imsi;
        String user = original.substring(0, at);
        String realm = original.substring(at);
        if (user.length() == 16
            && (user.charAt(0) == '0' || user.charAt(0) == '1' || user.charAt(0) == '6')
            && isDigits(user.substring(1))) {
            return user.charAt(0) + imsi + realm;
        }
        return imsi + realm;
    }

    /** Extracts the Chrome/x.y.z.w version token from a WebView User-Agent string. */
    static String extractChromeVersion(String userAgent) {
        if (userAgent == null || userAgent.isEmpty()) return null;
        int marker = userAgent.indexOf("Chrome/");
        if (marker < 0) return null;
        int start = marker + "Chrome/".length();
        int end = start;
        while (end < userAgent.length()) {
            char ch = userAgent.charAt(end);
            if ((ch >= '0' && ch <= '9') || ch == '.') end++;
            else break;
        }
        if (end <= start) return null;
        String version = userAgent.substring(start, end);
        return version.contains(".") ? version : null;
    }

    /**
     * Rewrites the Android device/build tuple in a WebView UA while preserving
     * both the real host Chromium version (when requested) and any custom
     * app-appended suffix after `Safari/537.36`.
     */
    static String rewriteUserAgent(String original, String fallbackUa, String androidVersion,
                                   String model, String buildId, boolean preserveChromeVersion) {
        if (fallbackUa == null || fallbackUa.isEmpty()) return original;
        if (original == null || original.isEmpty()) return fallbackUa;

        if (!preserveChromeVersion) {
            String suffix = trailingCustomSuffix(original);
            return suffix.isEmpty() ? fallbackUa : fallbackUa + suffix;
        }

        int open = original.indexOf("(Linux; Android ");
        if (open < 0) {
            String suffix = trailingCustomSuffix(original);
            return suffix.isEmpty() ? fallbackUa : fallbackUa + suffix;
        }
        int close = original.indexOf(')', open);
        if (close < 0) return fallbackUa;

        String segment = original.substring(open, close + 1);
        boolean hasWv = segment.endsWith("; wv)");
        String ver = (androidVersion == null || androidVersion.isEmpty()) ? "17" : androidVersion;
        String dev = (model == null || model.isEmpty()) ? "Pixel 7" : model;
        String build = (buildId == null || buildId.isEmpty()) ? "" : buildId;
        StringBuilder replacement = new StringBuilder(64);
        replacement.append("(Linux; Android ").append(ver).append("; ").append(dev);
        if (!build.isEmpty()) replacement.append(" Build/").append(build);
        if (hasWv) replacement.append("; wv");
        replacement.append(')');
        return original.substring(0, open) + replacement + original.substring(close + 1);
    }

    private static String trailingCustomSuffix(String ua) {
        int safari = ua.indexOf("Safari/");
        if (safari < 0) return "";
        int end = safari + "Safari/".length();
        while (end < ua.length() && !Character.isWhitespace(ua.charAt(end))) end++;
        return end < ua.length() ? ua.substring(end) : "";
    }

    /**
     * Rewrites the JVM process-local `http.agent` string inherited from Zygote
     * (`Dalvik/2.1.0 (Linux; U; Android <ver>; <model> Build/<id>)`) so
     * HttpURLConnection / OkHttp match the spoofed Build and WebView profile.
     */
    static String rewriteDalvikAgent(String current, String androidVersion, String model,
                                     String buildId) {
        if (current == null || !current.startsWith("Dalvik/")) return current;
        int open = current.indexOf('(');
        int close = open >= 0 ? current.indexOf(')', open) : -1;
        if (open < 0 || close < 0) return current;
        String ver = (androidVersion == null || androidVersion.isEmpty()) ? "17" : androidVersion;
        String dev = (model == null || model.isEmpty()) ? "Pixel 7" : model;
        StringBuilder updated = new StringBuilder(64);
        updated.append("(Linux; U; Android ").append(ver).append("; ").append(dev);
        if (buildId != null && !buildId.isEmpty()) {
            updated.append(" Build/").append(buildId);
        }
        updated.append(')');
        return current.substring(0, open) + updated + current.substring(close + 1);
    }

    /** ITU-T E.212 MCCs that predominantly assign 3-digit MNCs (North America, etc.). */
    private static boolean isThreeDigitMncMcc(String mcc) {
        switch (mcc) {
            case "302":
            case "310":
            case "311":
            case "312":
            case "313":
            case "314":
            case "315":
            case "316":
            case "334":
                return true;
            default:
                return false;
        }
    }

    static boolean isDigits(String value) {
        if (value == null || value.isEmpty()) return false;
        for (int index = 0; index < value.length(); index++) {
            char ch = value.charAt(index);
            if (ch < '0' || ch > '9') return false;
        }
        return true;
    }

    static boolean isHex(String value) {
        if (value == null || value.isEmpty()) return false;
        for (int index = 0; index < value.length(); index++) {
            if (Character.digit(value.charAt(index), 16) < 0) return false;
        }
        return true;
    }

    static boolean isZero(String value) {
        for (int index = 0; index < value.length(); index++) {
            if (value.charAt(index) != '0') return false;
        }
        return true;
    }

    static boolean isZeroId(String value) {
        for (int index = 0; index < value.length(); index++) {
            char ch = value.charAt(index);
            if (ch != '0' && ch != '-') return false;
        }
        return true;
    }

    static boolean isPlaceholder(String value) {
        return value == null || value.isEmpty() || "unknown".equalsIgnoreCase(value)
            || isZero(value);
    }

    /**
     * AOSP returns "02:00:00:00:00:00" (WifiInfo.DEFAULT_MAC_ADDRESS /
     * BluetoothAdapter.DEFAULT_MAC_ADDRESS) to ordinary apps on Android 6+.
     * Replacing that sentinel would expose a real-looking MAC to an unprivileged
     * caller, creating an immediate hook fingerprint.
     */
    static boolean isPlaceholderMac(String value) {
        if (isPlaceholder(value)) return true;
        String lower = value.toLowerCase(Locale.ROOT);
        return "02:00:00:00:00:00".equals(lower)
            || "00:00:00:00:00:00".equals(lower)
            || "ff:ff:ff:ff:ff:ff".equals(lower);
    }

    static boolean isPlaceholderMacBytes(byte[] value) {
        if (value == null || value.length == 0 || allZero(value)) return true;
        if (value.length == 6 && value[0] == 0x02 && value[1] == 0 && value[2] == 0
            && value[3] == 0 && value[4] == 0 && value[5] == 0) {
            return true;
        }
        for (byte item : value) {
            if (item != (byte) 0xff) return false;
        }
        return true;
    }

    static boolean allZero(byte[] value) {
        for (byte item : value) {
            if (item != 0) return false;
        }
        return true;
    }

    static byte[] hex(String value) {
        if (value == null || value.length() % 2 != 0) return new byte[0];
        byte[] bytes = new byte[value.length() / 2];
        for (int index = 0; index < bytes.length; index++) {
            int high = Character.digit(value.charAt(index * 2), 16);
            int low = Character.digit(value.charAt(index * 2 + 1), 16);
            if (high < 0 || low < 0) return new byte[0];
            bytes[index] = (byte) ((high << 4) | low);
        }
        return bytes;
    }

    static String hexLower(byte[] value) {
        char[] text = new char[value.length * 2];
        for (int index = 0; index < value.length; index++) {
            int byteValue = value[index] & 0xff;
            text[index * 2] = Character.forDigit(byteValue >>> 4, 16);
            text[index * 2 + 1] = Character.forDigit(byteValue & 0x0f, 16);
        }
        return new String(text);
    }

    static byte[] parseMac(String value) {
        if (value == null || value.length() != 17) return null;
        byte[] result = new byte[6];
        for (int index = 0; index < result.length; index++) {
            int high = Character.digit(value.charAt(index * 3), 16);
            int low = Character.digit(value.charAt(index * 3 + 1), 16);
            if (high < 0 || low < 0) return null;
            result[index] = (byte) ((high << 4) | low);
        }
        return result;
    }
}
