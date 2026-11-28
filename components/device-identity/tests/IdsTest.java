// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

/** Host-JVM checks for HMAC, carrier-prefix, Luhn and User-Agent helpers. */
public final class IdsTest {
    public static void main(String[] args) {
        byte[] key = new byte[32];
        for (int index = 0; index < key.length; index++) key[index] = 0x33;
        byte[] mac = Ids.mac(key, "wlan0");
        assertEquals(6, mac.length);
        assertEquals(0x02, mac[0] & 0x03);
        assertEquals(Ids.macText(Ids.mac(key, "wlan0")), Ids.macText(mac));

        int sensor = Ids.sensorId(key, "accelerometer|1|vendor");
        if (sensor == 0 || sensor == -1) throw new AssertionError("sentinel sensor id");

        String uuid = Ids.volumeUuid(key, "1234-5678");
        if (!uuid.matches("[0-9A-F]{4}-[0-9A-F]{4}")) throw new AssertionError(uuid);
        if (Ids.positiveLong(key, "external_primary") <= 0) throw new AssertionError("long");
        if (!Ids.hex16(key, "external_primary").matches("[0-9a-f]{16}")) {
            throw new AssertionError("media store version");
        }

        // Luhn matches known valid sample 490154203237518.
        assertEquals(8, Ids.luhnCheckDigit("49015420323751"));

        // Carrier-preserving IMSI keeps 5-digit China Mobile and 6-digit US MCC+MNC.
        String derivedImsi = "310260987654321";
        String cnImsi = Ids.carrierImsi("460001234567890", derivedImsi, "46000", true);
        assertEquals(15, cnImsi.length());
        if (!cnImsi.startsWith("46000") || cnImsi.equals("460001234567890")) {
            throw new AssertionError("bad CN IMSI: " + cnImsi);
        }
        String usImsi = Ids.carrierImsi("310410111222333", derivedImsi, null, true);
        assertEquals("310410987654321", usImsi);
        assertEquals(derivedImsi, Ids.carrierImsi("460001234567890", derivedImsi, "46000", false));

        // Carrier-preserving ICCID keeps original length (19 or 20), 6-digit prefix & Luhn check.
        String derivedIccid = "89012609876543210123";
        String cnIccid20 = Ids.carrierIccid("89860012345678901234", derivedIccid, true);
        assertEquals(20, cnIccid20.length());
        if (!cnIccid20.startsWith("898600") || !luhnValid(cnIccid20)) {
            throw new AssertionError("bad 20-digit ICCID: " + cnIccid20);
        }
        String cnIccid19 = Ids.carrierIccid("8986011234567890123", derivedIccid, true);
        assertEquals(19, cnIccid19.length());
        if (!cnIccid19.startsWith("898601") || !luhnValid(cnIccid19)) {
            throw new AssertionError("bad 19-digit ICCID: " + cnIccid19);
        }
        assertEquals(derivedIccid, Ids.carrierIccid("89860012345678901234", derivedIccid, false));

        // 3GPP TS 23.003 §19.3.2 NAI (EAP-AKA '0' / EAP-SIM '1' / EAP-AKA' '6' + 15-digit IMSI).
        assertEquals("0460009999999999@wlan.mnc000.mcc460.3gppnetwork.org",
            Ids.rewriteNai("0460001234567890@wlan.mnc000.mcc460.3gppnetwork.org", "460009999999999"));
        assertEquals("6460009999999999@wlan.mnc000.mcc460.3gppnetwork.org",
            Ids.rewriteNai("6460001234567890@wlan.mnc000.mcc460.3gppnetwork.org", "460009999999999"));

        // WebView UA rewriting keeps host Chrome version and app-appended custom suffix.
        String hostUa = "Mozilla/5.0 (Linux; Android 15; SM-S928B Build/AP3A.240905.015; wv) "
            + "AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/133.0.6943.137 "
            + "Mobile Safari/537.36 MyHybridApp/2.4";
        assertEquals("133.0.6943.137", Ids.extractChromeVersion(hostUa));
        String fallback = "Mozilla/5.0 (Linux; Android 17; Pixel 7 Build/CP4A.261105.040.A1; wv) "
            + "AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/140.0.7339.207 "
            + "Mobile Safari/537.36";
        String preserved = Ids.rewriteUserAgent(
            hostUa, fallback, "17", "Pixel 7", "CP4A.261105.040.A1", true);
        if (!preserved.contains("Android 17; Pixel 7 Build/CP4A.261105.040.A1; wv")
            || !preserved.contains("Chrome/133.0.6943.137")
            || !preserved.endsWith(" MyHybridApp/2.4")) {
            throw new AssertionError("unexpected preserved UA: " + preserved);
        }
        String explicit = Ids.rewriteUserAgent(
            hostUa, fallback, "17", "Pixel 7", "CP4A.261105.040.A1", false);
        if (!explicit.contains("Chrome/140.0.7339.207") || !explicit.endsWith(" MyHybridApp/2.4")) {
            throw new AssertionError("unexpected explicit UA: " + explicit);
        }

        // Dalvik http.agent alignment keeps Dalvik prefix and updates Android/model/build.
        String dalvik = Ids.rewriteDalvikAgent(
            "Dalvik/2.1.0 (Linux; U; Android 15; SM-S928B Build/AP3A.240905.015)",
            "17", "Pixel 7", "CP4A.261105.040.A1");
        assertEquals("Dalvik/2.1.0 (Linux; U; Android 17; Pixel 7 Build/CP4A.261105.040.A1)",
            dalvik);

        // AOSP default privacy MAC sentinels must be detected and preserved.
        if (!Ids.isPlaceholderMac("02:00:00:00:00:00")
            || !Ids.isPlaceholderMac("00:00:00:00:00:00")
            || !Ids.isPlaceholderMac("FF:FF:FF:FF:FF:FF")
            || Ids.isPlaceholderMac("02:aa:bb:cc:dd:ee")) {
            throw new AssertionError("MAC placeholder check failed");
        }
        if (!Ids.isPlaceholderMacBytes(new byte[] { 0x02, 0, 0, 0, 0, 0 })
            || !Ids.isPlaceholderMacBytes(new byte[] { 0, 0, 0, 0, 0, 0 })
            || Ids.isPlaceholderMacBytes(mac)) {
            throw new AssertionError("MAC byte placeholder check failed");
        }

        System.out.println("Secondary identifier HMAC, carrier and UA contract passed");
    }

    private static boolean luhnValid(String value) {
        String payload = value.substring(0, value.length() - 1);
        int check = value.charAt(value.length() - 1) - '0';
        return Ids.luhnCheckDigit(payload) == check;
    }

    private static void assertEquals(Object expected, Object actual) {
        if (!expected.equals(actual)) {
            throw new AssertionError("expected " + expected + ", got " + actual);
        }
    }
}
