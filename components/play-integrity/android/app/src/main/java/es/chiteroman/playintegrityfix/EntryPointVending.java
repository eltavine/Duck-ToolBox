/* Derived from Play Integrity Fork, osm0sis, chiteroman and contributors.
 * Source: https://github.com/osm0sis/PlayIntegrityFork/tree/23ec56c2440c4fd1a5e893a23ef7861d6366a828
 * SPDX-License-Identifier: GPL-3.0-only
 * Modified 2026-10-23: independent engine packaging, bounded configuration and runtime operations.
 */
package es.chiteroman.playintegrityfix;

import android.annotation.SuppressLint;
import android.os.Build;
import java.lang.reflect.Field;
import android.util.Log;
import org.lsposed.hiddenapibypass.HiddenApiBypass;

public final class EntryPointVending {

    private static void LOG(String msg) {
        Log.d("PIF/Java:PS", msg);
    }

    @SuppressLint("DefaultLocale")
    public static void init(int verboseLogs, int spoofVendingFinger, int spoofVendingSdk, String vendingFingerprintValue) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            HiddenApiBypass.addHiddenApiExemptions("");
        }
        // Only spoof FINGERPRINT to Play Store if not forcing Android <13 Play Integrity verdict
        if (spoofVendingSdk < 1) {
            if (spoofVendingFinger < 1) return;
            String oldValue;
            try {
                Field field = Build.class.getDeclaredField("FINGERPRINT");
                field.setAccessible(true);
                try {
                    Field accessFlagsField = Field.class.getDeclaredField("accessFlags");
                    accessFlagsField.setAccessible(true);
                    accessFlagsField.setInt(field, field.getModifiers() & ~java.lang.reflect.Modifier.FINAL);
                } catch (NoSuchFieldException | IllegalAccessException e) {
                    LOG("Couldn't modify accessFlags for FINGERPRINT: " + e);
                }
                oldValue = String.valueOf(field.get(null));
                if (oldValue.equals(vendingFingerprintValue)) {
                    if (verboseLogs > 2) LOG(String.format("[FINGERPRINT]: %s (unchanged)", oldValue));
                    field.setAccessible(false);
                    return;
                }
                try {
                    setFieldNative(field.getDeclaringClass(), field, field.getType().getName(), vendingFingerprintValue);
                } catch (Exception e) {
                    LOG("Native setField failed for FINGERPRINT: " + e);
                }
                field.setAccessible(false);
                LOG(String.format("[FINGERPRINT]: %s -> %s", oldValue, vendingFingerprintValue));
            } catch (NoSuchFieldException e) {
                LOG("FINGERPRINT field not found: " + e);
            } catch (SecurityException | IllegalAccessException | IllegalArgumentException |
                     NullPointerException | ExceptionInInitializerError e) {
                LOG("FINGERPRINT field not accessible: " + e);
            }
        } else {
            int requestSdk = spoofVendingSdk == 1 ? 32 : spoofVendingSdk;
            int targetSdk = Math.min(Build.VERSION.SDK_INT, requestSdk);
            int oldValue;
            try {
                Field field = Build.VERSION.class.getDeclaredField("SDK_INT");
                field.setAccessible(true);
                try {
                    Field accessFlagsField = Field.class.getDeclaredField("accessFlags");
                    accessFlagsField.setAccessible(true);
                    accessFlagsField.setInt(field, field.getModifiers() & ~java.lang.reflect.Modifier.FINAL);
                } catch (NoSuchFieldException | IllegalAccessException e) {
                    LOG("Couldn't modify accessFlags for SDK_INT: " + e);
                }
                oldValue = field.getInt(null);
                if (oldValue == targetSdk) {
                    if (verboseLogs > 2) LOG(String.format("[SDK_INT]: %d (unchanged)", oldValue));
                } else {
                    try {
                        setFieldNative(field.getDeclaringClass(), field, field.getType().getName(), targetSdk);
                    } catch (Exception e) {
                        LOG("Native setField failed for SDK_INT: " + e);
                    }
                    LOG(String.format("[SDK_INT]: %d -> %d", oldValue, targetSdk));
                }
                field.setAccessible(false);
            } catch (NoSuchFieldException e) {
                LOG("SDK_INT field not found: " + e);
            } catch (SecurityException | IllegalAccessException | IllegalArgumentException |
                     NullPointerException | ExceptionInInitializerError e) {
                LOG("SDK_INT field not accessible: " + e);
            }
            // Android 16+ (AOSP Build.VERSION.SDK_INT_FULL = major * 100000 + minor).
            try {
                Field fullField = Build.VERSION.class.getDeclaredField("SDK_INT_FULL");
                fullField.setAccessible(true);
                try {
                    Field accessFlagsField = Field.class.getDeclaredField("accessFlags");
                    accessFlagsField.setAccessible(true);
                    accessFlagsField.setInt(fullField, fullField.getModifiers() & ~java.lang.reflect.Modifier.FINAL);
                } catch (NoSuchFieldException | IllegalAccessException e) {
                    LOG("Couldn't modify accessFlags for SDK_INT_FULL: " + e);
                }
                int oldFull = fullField.getInt(null);
                int targetFull = targetSdk * 100000;
                if (oldFull > targetFull) {
                    try {
                        setFieldNative(fullField.getDeclaringClass(), fullField, fullField.getType().getName(), targetFull);
                    } catch (Exception e) {
                        LOG("Native setField failed for SDK_INT_FULL: " + e);
                    }
                    LOG(String.format("[SDK_INT_FULL]: %d -> %d", oldFull, targetFull));
                }
                fullField.setAccessible(false);
            } catch (NoSuchFieldException ignored) {
                // SDK_INT_FULL was introduced in Android 16 (API 36).
            } catch (SecurityException | IllegalAccessException | IllegalArgumentException |
                     NullPointerException | ExceptionInInitializerError e) {
                LOG("SDK_INT_FULL field not accessible: " + e);
            }
        }
    }

    private static native void setFieldNative(Class<?> targetClass, Field field, String type, Object value);
}
