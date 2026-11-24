// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

/** Host-JVM checks for HMAC-driven secondary identifiers. */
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
        System.out.println("Secondary identifier HMAC contract passed");
    }

    private static void assertEquals(Object expected, Object actual) {
        if (!expected.equals(actual)) {
            throw new AssertionError("expected " + expected + ", got " + actual);
        }
    }
}
