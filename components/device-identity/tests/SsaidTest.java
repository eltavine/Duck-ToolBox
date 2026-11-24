// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

/** Host-JVM checks for the SSAID contract shared with `duck-identity`. */
public final class SsaidTest {
    public static void main(String[] args) throws Exception {
        byte[] key = new byte[32];
        for (int index = 0; index < key.length; index++) key[index] = 0x22;
        assertEquals("17173469606fbfe7", Ssaid.compute(key, "test".getBytes(java.nio.charset.StandardCharsets.UTF_8)));
        assertEquals("a6079e86584f39a6", Ssaid.compute(key, new byte[0]));
        byte[] material = Ssaid.material(new byte[][] {{1, 2}, {3}});
        assertEquals("0000000201020000000103", hex(material));
        System.out.println("SSAID HMAC and certificate framing contract passed");
    }

    private static String hex(byte[] value) {
        StringBuilder text = new StringBuilder(value.length * 2);
        for (byte item : value) text.append(String.format("%02x", item));
        return text.toString();
    }

    private static void assertEquals(String expected, String actual) {
        if (!expected.equals(actual)) {
            throw new AssertionError("expected " + expected + ", got " + actual);
        }
    }
}
