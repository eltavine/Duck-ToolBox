// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import android.content.ContentResolver;
import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.media.MediaDrm;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONObject;
import org.lsposed.hiddenapibypass.HiddenApiBypass;

import java.io.ByteArrayOutputStream;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * Process-local identifier policy. It never writes settings, properties or
 * package state; values come from the Device Faker profile resolved by the
 * root companion and are derived once per process.
 *
 * <p>Each hook first calls the platform implementation when the API has an
 * access check (telephony, serial, DRM, build serial). Denials therefore keep
 * their original exception and a hook cannot widen an app's permissions.
 */
public final class IdentityHooks {
    private static final String TAG = "DuckIdentity";
    private static final String ANDROID_ID = "android_id";
    private static final String DRM_DEVICE_UNIQUE_ID = "deviceUniqueId";
    private static final Class<?>[] NO_ARGS = new Class<?>[0];
    private static final Class<?>[] INT_ARG = new Class<?>[] { int.class };

    private static native Method hook(Method target, Object owner, Method callback);
    private static native boolean deoptimize(Method method);

    private final String packageName;
    private final int userId;
    private final byte[] ssaidKey;
    private final byte[] mediaDrm;
    private final String serial;
    private final String tac;
    private final String[] imei;
    private final String[] meid;
    private final String[] imsi;
    private final String[] iccid;
    private final List<Hook> installed = new ArrayList<>();
    private volatile String ssaid;

    private IdentityHooks(JSONObject plan) {
        packageName = plan.optString("package_name");
        userId = plan.optInt("user_id");
        ssaidKey = hex(plan.optString("ssaid_key"));
        mediaDrm = hex(plan.optString("media_drm"));
        serial = plan.optString("serial");
        tac = plan.optString("tac");
        imei = strings(plan, "imei");
        meid = strings(plan, "meid");
        imsi = strings(plan, "imsi");
        iccid = strings(plan, "iccid");
        if (packageName.isEmpty() || ssaidKey.length != 32 || mediaDrm.length == 0
            || serial.isEmpty() || tac.isEmpty() || imei.length == 0) {
            throw new IllegalArgumentException("incomplete identity plan");
        }
    }

    public static int install(String json) {
        try {
            if (Build.VERSION.SDK_INT >= 28) {
                HiddenApiBypass.addHiddenApiExemptions(
                    "Landroid/app/ActivityThread;",
                    "Landroid/app/ActivityThread$ApplicationThread;",
                    "Landroid/provider/Settings$Secure;");
            }
            IdentityHooks policy = new IdentityHooks(new JSONObject(json));
            policy.installSettings();
            policy.installBuild();
            policy.installMediaDrm();
            policy.installTelephony();
            return policy.installed.size();
        } catch (Throwable error) {
            // A rejected identity must not abort application startup.
            Log.w(TAG, "identity hooks unavailable: " + error.getClass().getSimpleName());
            return 0;
        }
    }

    private void installSettings() {
        hook(Settings.Secure.class, "getString",
            new Class<?>[] { ContentResolver.class, String.class }, Kind.SSAID);
        // Hidden per-user variant; absent on some releases.
        optional(Settings.Secure.class, "getStringForUser",
            new Class<?>[] { ContentResolver.class, String.class, int.class }, Kind.SSAID_USER);
    }

    private void installBuild() {
        hook(Build.class, "getSerial", NO_ARGS, Kind.SERIAL);
    }

    private void installMediaDrm() {
        hook(MediaDrm.class, "getPropertyByteArray", new Class<?>[] { String.class }, Kind.MEDIA_DRM);
    }

    private void installTelephony() {
        try {
            Class<?> telephony = Class.forName("android.telephony.TelephonyManager");
            hook(telephony, "getImei", NO_ARGS, Kind.IMEI);
            hook(telephony, "getImei", INT_ARG, Kind.IMEI_SLOT);
            hook(telephony, "getMeid", NO_ARGS, Kind.MEID);
            hook(telephony, "getMeid", INT_ARG, Kind.MEID_SLOT);
            hook(telephony, "getDeviceId", NO_ARGS, Kind.DEVICE_ID);
            hook(telephony, "getDeviceId", INT_ARG, Kind.DEVICE_ID_SLOT);
            hook(telephony, "getSubscriberId", NO_ARGS, Kind.IMSI);
            hook(telephony, "getSimSerialNumber", NO_ARGS, Kind.ICCID);
            optional(telephony, "getPrimaryImei", NO_ARGS, Kind.IMEI);
            optional(telephony, "getSerial", NO_ARGS, Kind.SERIAL);
            optional(telephony, "getTypeAllocationCode", NO_ARGS, Kind.TAC);
            optional(telephony, "getTypeAllocationCode", INT_ARG, Kind.TAC_SLOT);
        } catch (ClassNotFoundException | LinkageError ignored) {
            // Devices without a telephony stack still keep the other hooks.
        }
    }

    private void optional(Class<?> owner, String name, Class<?>[] parameters, Kind kind) {
        try {
            hook(owner.getDeclaredMethod(name, parameters), kind);
        } catch (NoSuchMethodException | RuntimeException ignored) {
            // The interface does not exist on this Android release.
        }
    }

    private void hook(Class<?> owner, String name, Class<?>[] parameters, Kind kind) {
        try {
            hook(owner.getDeclaredMethod(name, parameters), kind);
        } catch (NoSuchMethodException | RuntimeException ignored) {
            // Keep installing the remaining surfaces.
        }
    }

    private void hook(Method target, Kind kind) {
        try {
            target.setAccessible(true);
            Hook callback = new Hook(this, kind, Modifier.isStatic(target.getModifiers()));
            Method receiver = Hook.class.getDeclaredMethod("invoke", Object[].class);
            Method backup = hook(target, callback, receiver);
            if (backup == null) {
                Log.w(TAG, "rejected hook: " + target.getDeclaringClass().getName() + "." + target.getName());
                return;
            }
            backup.setAccessible(true);
            callback.backup = backup;
            installed.add(callback);
        } catch (NoSuchMethodException | RuntimeException ignored) {
            // A single unsupported method must not discard the others.
        }
    }

    private String imei(int slot) {
        return imei[Math.max(0, Math.min(imei.length - 1, slot))];
    }

    private String meid(int slot) {
        return meid[Math.max(0, Math.min(meid.length - 1, slot))];
    }

    private String imsi(int slot) {
        return imsi[Math.max(0, Math.min(imsi.length - 1, slot))];
    }

    private String iccid(int slot) {
        return iccid[Math.max(0, Math.min(iccid.length - 1, slot))];
    }

    private byte[] mediaDrm(byte[] original) {
        if (original == null || original.length == 0) return original;
        if (mediaDrm.length == original.length) return mediaDrm;
        byte[] value = new byte[original.length];
        System.arraycopy(mediaDrm, 0, value, 0, Math.min(mediaDrm.length, value.length));
        return value;
    }

    private String ssaid() {
        String value = ssaid;
        if (value != null) return value;
        synchronized (this) {
            if (ssaid == null) {
                byte[] material = signerMaterial();
                try {
                    Mac mac = Mac.getInstance("HmacSHA256");
                    mac.init(new SecretKeySpec(ssaidKey, "HmacSHA256"));
                    ssaid = hexLower(Arrays.copyOf(mac.doFinal(material), 8));
                } catch (Exception error) {
                    // HMAC-SHA256 is required by the platform; keep a stable
                    // non-placeholder fallback if a vendor removes it.
                    ssaid = hexLower(Arrays.copyOf(ssaidKey, 8));
                }
            }
            return ssaid;
        }
    }

    /**
     * Builds the same length-prefixed certificate material as AOSP's
     * SettingsProvider. Without an application context the package name is a
     * deterministic fallback, so the value stays stable for this install.
     */
    private byte[] signerMaterial() {
        Context context = application();
        if (context == null) return packageName.getBytes(StandardCharsets.UTF_8);
        try {
            PackageManager manager = context.getPackageManager();
            PackageInfo info;
            Signature[] signers;
            if (Build.VERSION.SDK_INT >= 28) {
                info = manager.getPackageInfo(packageName, PackageManager.GET_SIGNING_CERTIFICATES);
                signers = info.signingInfo != null
                    ? info.signingInfo.getApkContentsSigners()
                    : info.signatures;
            } else {
                info = manager.getPackageInfo(packageName, PackageManager.GET_SIGNATURES);
                signers = info.signatures;
            }
            if (signers == null || signers.length == 0) {
                return packageName.getBytes(StandardCharsets.UTF_8);
            }
            ByteArrayOutputStream output = new ByteArrayOutputStream();
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            for (Signature signer : signers) {
                byte[] value = digest.digest(signer.toByteArray());
                output.write((value.length >>> 24) & 0xff);
                output.write((value.length >>> 16) & 0xff);
                output.write((value.length >>> 8) & 0xff);
                output.write(value.length & 0xff);
                output.write(value);
            }
            return output.toByteArray();
        } catch (Throwable error) {
            return packageName.getBytes(StandardCharsets.UTF_8);
        }
    }

    private static Context application() {
        try {
            Class<?> thread = Class.forName("android.app.ActivityThread");
            Method current = thread.getDeclaredMethod("currentApplication");
            current.setAccessible(true);
            return (Context) current.invoke(null);
        } catch (Throwable error) {
            return null;
        }
    }

    private static String[] strings(JSONObject plan, String key) {
        JSONArray array = plan.optJSONArray(key);
        if (array == null || array.length() == 0) return new String[] { "" };
        String[] values = new String[array.length()];
        for (int index = 0; index < array.length(); index++) values[index] = array.optString(index);
        return values;
    }

    private static byte[] hex(String value) {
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

    private static String hexLower(byte[] value) {
        char[] text = new char[value.length * 2];
        for (int index = 0; index < value.length; index++) {
            int byteValue = value[index] & 0xff;
            text[index * 2] = Character.forDigit(byteValue >>> 4, 16);
            text[index * 2 + 1] = Character.forDigit(byteValue & 0x0f, 16);
        }
        return new String(text);
    }

    enum Kind {
        SSAID,
        SSAID_USER,
        SERIAL,
        MEDIA_DRM,
        IMEI,
        IMEI_SLOT,
        MEID,
        MEID_SLOT,
        DEVICE_ID,
        DEVICE_ID_SLOT,
        IMSI,
        ICCID,
        TAC,
        TAC_SLOT
    }

    public static final class Hook {
        private final IdentityHooks policy;
        private final Kind kind;
        private final boolean isStatic;
        private Method backup;

        Hook(IdentityHooks policy, Kind kind, boolean isStatic) {
            this.policy = policy;
            this.kind = kind;
            this.isStatic = isStatic;
        }

        public Object invoke(Object[] args) throws Throwable {
            switch (kind) {
                case SSAID:
                    if (args.length >= 2 && ANDROID_ID.equals(args[1]) && args[0] != null) {
                        return policy.ssaid();
                    }
                    return call(args);
                case SSAID_USER:
                    if (args.length >= 2 && ANDROID_ID.equals(args[1]) && args[0] != null) {
                        return policy.ssaid();
                    }
                    return call(args);
                case SERIAL: {
                    Object original = call(args);
                    return original == null ? null : policy.serial;
                }
                case MEDIA_DRM: {
                    Object original = call(args);
                    if (!(original instanceof byte[]) || args.length < 2
                        || !DRM_DEVICE_UNIQUE_ID.equals(args[1])) {
                        return original;
                    }
                    return policy.mediaDrm((byte[]) original);
                }
                case IMEI:
                    return text(call(args), policy.imei(0));
                case IMEI_SLOT:
                    return text(call(args), policy.imei(slot(args)));
                case MEID:
                    return text(call(args), policy.meid(0));
                case MEID_SLOT:
                    return text(call(args), policy.meid(slot(args)));
                case DEVICE_ID: {
                    String value = (String) call(args);
                    return text(value, value != null && value.length() == 14 && isHex(value)
                        ? policy.meid(0) : policy.imei(0));
                }
                case DEVICE_ID_SLOT: {
                    String value = (String) call(args);
                    int slot = slot(args);
                    return text(value, value != null && value.length() == 14 && isHex(value)
                        ? policy.meid(slot) : policy.imei(slot));
                }
                case IMSI:
                    return text(call(args), policy.imsi(0));
                case ICCID:
                    return text(call(args), policy.iccid(0));
                case TAC:
                    return text(call(args), policy.tac);
                case TAC_SLOT:
                    return text(call(args), policy.tac);
                default:
                    return call(args);
            }
        }

        private int slot(Object[] args) {
            if (isStatic || args.length < 1 || !(args[args.length - 1] instanceof Integer)) return 0;
            return (Integer) args[args.length - 1];
        }

        /** Keeps null and empty results so a hook never invents availability. */
        private static String text(Object original, String replacement) {
            if (!(original instanceof String)) return original == null ? null : (String) original;
            String value = (String) original;
            return value.isEmpty() || isZero(value) ? value : replacement;
        }

        private static boolean isZero(String value) {
            for (int index = 0; index < value.length(); index++) {
                if (value.charAt(index) != '0') return false;
            }
            return true;
        }

        private static boolean isHex(String value) {
            for (int index = 0; index < value.length(); index++) {
                if (Character.digit(value.charAt(index), 16) < 0) return false;
            }
            return true;
        }

        private Object call(Object[] args) throws Throwable {
            Method original;
            // Other threads wait until installation publishes an accessible backup.
            synchronized (this) {
                original = backup;
            }
            if (original == null) throw new IllegalStateException("identity backup unavailable");
            Object receiver = isStatic ? null : args[0];
            Object[] parameters = isStatic ? args : Arrays.copyOfRange(args, 1, args.length);
            try {
                return original.invoke(receiver, parameters);
            } catch (InvocationTargetException failure) {
                throw failure.getCause();
            }
        }
    }
}
