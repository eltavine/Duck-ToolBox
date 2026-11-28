// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;

import org.json.JSONArray;
import org.json.JSONObject;
import org.lsposed.hiddenapibypass.HiddenApiBypass;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Process-local identifier policy. It never writes settings, properties or
 * package state; values come from the Device Faker profile resolved by the
 * root companion and are derived once per process.
 */
public final class IdentityHooks {
    /** Must match `duck_identity::CONTRACT`; unknown versions are ignored. */
    private static final int CONTRACT = 1;
    static final String ANDROID_ID = "android_id";
    private static final Class<?>[] NO_ARGS = new Class<?>[0];

    private static native Method hook(Method target, Object owner, Method callback);

    private static native boolean deoptimize(Method target);

    private static native boolean installVulkan(byte[] deviceUuid, byte[] driverUuid,
                                                byte[] pipelineUuid);

    private static native boolean installNativeDrm(byte[] deviceUniqueId);

    final String packageName;
    final byte[] ssaidKey;
    final byte[] mediaDrm;
    final String serial;
    final String tac;
    final String[] imei;
    final String[] meid;
    final String[] imsi;
    final String[] iccid;
    final String eid;
    final String gsfId;
    final String deviceName;
    final int bootCount;
    final String advertisingId;
    final String appsetId;
    final String firebaseId;
    final String wifiMac;
    final String bluetoothMac;
    final byte[] macKey;
    final byte[] sensorKey;
    final byte[] storageKey;
    final byte[] mediaStoreKey;
    final byte[] vulkanDeviceUuid;
    final byte[] vulkanDriverUuid;
    final byte[] vulkanPipelineUuid;
    final long mediaStoreGeneration;
    final boolean preserveCarrierPrefix;
    final boolean spoofNativeDrm;
    final IdentityWebView webView;

    private final List<Hook> installed = new ArrayList<>();
    private final Object appHooksLock = new Object();
    private volatile Context appContext;
    private volatile String ssaid;
    private volatile boolean adIdHooked;
    private volatile boolean appSetHooked;
    private volatile boolean firebaseHooked;
    private volatile Method firebaseForResult;

    private IdentityHooks(JSONObject plan) {
        packageName = plan.optString("package_name");
        ssaidKey = Ids.hex(plan.optString("ssaid_key"));
        mediaDrm = Ids.hex(plan.optString("media_drm"));
        serial = plan.optString("serial");
        tac = plan.optString("tac");
        imei = strings(plan, "imei");
        meid = strings(plan, "meid");
        imsi = strings(plan, "imsi");
        iccid = strings(plan, "iccid");
        eid = plan.optString("eid");
        gsfId = plan.optString("gsf_id");
        deviceName = plan.optString("device_name");
        bootCount = plan.optInt("boot_count", 0);
        advertisingId = plan.optString("advertising_id");
        appsetId = plan.optString("appset_id");
        firebaseId = plan.optString("firebase_id");
        wifiMac = plan.optString("mac");
        bluetoothMac = plan.optString("bluetooth_mac");
        macKey = Ids.hex(plan.optString("mac_key"));
        sensorKey = Ids.hex(plan.optString("sensor_key"));
        storageKey = Ids.hex(plan.optString("storage_key"));
        mediaStoreKey = Ids.hex(plan.optString("media_store_key"));
        vulkanDeviceUuid = Ids.hex(plan.optString("vulkan_device_uuid"));
        vulkanDriverUuid = Ids.hex(plan.optString("vulkan_driver_uuid"));
        vulkanPipelineUuid = Ids.hex(plan.optString("vulkan_pipeline_uuid"));
        mediaStoreGeneration = plan.optLong("media_store_generation");
        preserveCarrierPrefix = plan.optBoolean("preserve_carrier_prefix", false);
        spoofNativeDrm = plan.optBoolean("spoof_native_drm", true);
        webView = new IdentityWebView(
            this,
            plan.optString("webview_user_agent"),
            plan.optString("webview_model"),
            plan.optString("webview_platform_version"),
            plan.optString("webview_full_version"),
            plan.optBoolean("preserve_webview_version", false));
        if (packageName.isEmpty() || ssaidKey.length != 32 || mediaDrm.length != 32
            || serial.isEmpty() || tac.length() != 8 || imei.length == 0
            || imei[0].isEmpty() || meid.length == 0 || meid[0].isEmpty()
            || imsi.length == 0 || imsi[0].isEmpty() || iccid.length == 0
            || iccid[0].isEmpty()) {
            throw new IllegalArgumentException("incomplete identity plan");
        }
    }

    public static int install(String json) {
        try {
            if (Build.VERSION.SDK_INT >= 28) {
                HiddenApiBypass.addHiddenApiExemptions(
                    "Landroid/app/ActivityThread;",
                    "Landroid/app/ActivityThread$ApplicationThread;",
                    "Landroid/app/Application;",
                    "Landroid/provider/Settings$Secure;",
                    "Landroid/provider/Settings$Global;",
                    "Landroid/content/ContentResolver;",
                    "Landroid/telephony/TelephonyManager;");
            }
            JSONObject parsed = new JSONObject(json);
            if (parsed.optInt("version", 0) != CONTRACT) {
                return 0;
            }
            IdentityHooks policy = new IdentityHooks(parsed);
            policy.webView.applyDalvikUserAgent();
            IdentityInstaller.installAll(policy);
            policy.installNativeHooks();
            policy.installAppHooks(application());
            synchronized (policy.installed) {
                return policy.installed.size();
            }
        } catch (Throwable ignored) {
            return 0;
        }
    }

    private void installNativeHooks() {
        if (vulkanDeviceUuid.length == 16 && vulkanDriverUuid.length == 16
            && vulkanPipelineUuid.length == 16) {
            try {
                installVulkan(vulkanDeviceUuid, vulkanDriverUuid, vulkanPipelineUuid);
            } catch (Throwable ignored) {
                // Vulkan loader unavailable.
            }
        }
        if (spoofNativeDrm && mediaDrm.length == 32 && !Ids.allZero(mediaDrm)) {
            try {
                installNativeDrm(mediaDrm);
            } catch (Throwable ignored) {
                // Native MediaDrm unavailable.
            }
        }
    }

    /**
     * Installs app-ClassLoader hooks using `args[1]` (the already-initialized
     * ContextImpl passed to `Application.attach(Context)`) both before calling
     * `attach` (so subclass `attachBaseContext` code sees them) and after
     * `attach` returns (catching classes added by MultiDex / plugin loaders).
     */
    Object onAppAttach(Hook hook, Object[] args) throws Throwable {
        Context base = args.length > 1 && args[1] instanceof Context ? (Context) args[1] : null;
        if (base != null) {
            appContext = base;
            try {
                installAppHooks(base);
            } catch (Throwable ignored) {
                // Identity setup must never abort application startup.
            }
        }
        Object result = hook.call(args);
        Context attached = args.length > 0 && args[0] instanceof Context
            ? (Context) args[0] : base;
        if (attached != null) appContext = attached;
        try {
            installAppHooks(attached != null ? attached : application());
        } catch (Throwable ignored) {
            // Identity setup must never abort application startup.
        }
        return result;
    }

    Object onAppCreate(Hook hook, Object[] args) throws Throwable {
        try {
            Context context = args.length > 0 && args[0] instanceof Context
                ? (Context) args[0] : application();
            if (context != null) appContext = context;
            installAppHooks(context);
        } catch (Throwable ignored) {
            // Identity setup must never abort application startup.
        }
        return hook.call(args);
    }

    /**
     * Installs hooks on app-bundled SDK classes (GMS, Firebase, AndroidX WebKit)
     * under a dedicated lock so concurrent threads never double-hook the same
     * ArtMethod (which LSPlant documents as undefined behavior).
     */
    void installAppHooks(Context context) {
        if (context == null) return;
        if (adIdHooked && appSetHooked && firebaseHooked && webView.metadataInstalled()) return;
        ClassLoader loader;
        try {
            loader = context.getClassLoader();
        } catch (Throwable ignored) {
            return;
        }
        if (loader == null) return;
        synchronized (appHooksLock) {
            webView.installMetadata(loader);
            if (!adIdHooked) {
                if (advertisingId.isEmpty()) {
                    adIdHooked = true;
                } else if (hookLoaded(loader,
                    "com.google.android.gms.ads.identifier.AdvertisingIdClient$Info",
                    "getId", NO_ARGS, Kind.ADVERTISING_ID)) {
                    adIdHooked = true;
                }
            }
            if (!appSetHooked) {
                if (appsetId.isEmpty()) {
                    appSetHooked = true;
                } else if (hookLoaded(loader, "com.google.android.gms.appset.AppSetIdInfo",
                    "getId", NO_ARGS, Kind.APPSET_ID)) {
                    appSetHooked = true;
                }
            }
            if (!firebaseHooked) {
                if (firebaseId.isEmpty()) {
                    firebaseHooked = true;
                } else {
                    try {
                        Class<?> tasks = Class.forName(
                            "com.google.android.gms.tasks.Tasks", false, loader);
                        Class<?> installations = Class.forName(
                            "com.google.firebase.installations.FirebaseInstallations",
                            false, loader);
                        firebaseForResult = tasks.getMethod("forResult", Object.class);
                        if (installHook(installations.getDeclaredMethod("getId", NO_ARGS),
                            Kind.FIREBASE_ID)) {
                            firebaseHooked = true;
                        }
                    } catch (ClassNotFoundException | NoSuchMethodException | LinkageError
                             | RuntimeException ignored) {
                        // Firebase SDK absent or not yet loaded into this ClassLoader.
                    }
                }
            }
        }
    }

    boolean handlesSecureSetting(String name) {
        return "bluetooth_address".equals(name) || "bluetooth_address_2".equals(name)
            || "bluetooth_name".equals(name);
    }

    String replaceSecureSetting(String name, String original) {
        if (ANDROID_ID.equals(name)) {
            return Ids.isPlaceholder(original) ? original : ssaid();
        }
        if ("bluetooth_address".equals(name)) {
            return bluetoothMac.isEmpty() || Ids.isPlaceholderMac(original) ? null : bluetoothMac;
        }
        if ("bluetooth_address_2".equals(name)) {
            return !bluetoothMac.isEmpty() && macKey.length == 32
                && !Ids.isPlaceholderMac(original)
                ? Ids.macText(Ids.mac(macKey, "bluetooth-address-2")) : null;
        }
        if (Ids.isPlaceholder(original)) return original;
        if ("bluetooth_name".equals(name)) {
            return deviceName.isEmpty() ? null : deviceName;
        }
        return null;
    }

    boolean handlesGlobalSetting(String name) {
        return "device_name".equals(name) || "boot_count".equals(name);
    }

    String replaceGlobalSetting(String name, String original) {
        if (Ids.isPlaceholder(original)) return original;
        if ("device_name".equals(name)) {
            return deviceName.isEmpty() ? null : deviceName;
        }
        if ("boot_count".equals(name) && bootCount > 0) {
            try {
                return Integer.parseInt(original) > 0 ? Integer.toString(bootCount) : original;
            } catch (NumberFormatException ignored) {
                return original;
            }
        }
        return null;
    }

    String imei(int slot) {
        return imei[Math.max(0, Math.min(imei.length - 1, slot))];
    }

    String meid(int slot) {
        return meid[Math.max(0, Math.min(meid.length - 1, slot))];
    }

    String imsi(int slot) {
        return imsi[Math.max(0, Math.min(imsi.length - 1, slot))];
    }

    String iccid(int slot) {
        return iccid[Math.max(0, Math.min(iccid.length - 1, slot))];
    }

    Object firebaseTask() {
        Method method = firebaseForResult;
        if (method == null || firebaseId.isEmpty()) return null;
        try {
            return method.invoke(null, firebaseId);
        } catch (Throwable ignored) {
            return null;
        }
    }

    byte[] mediaDrm(byte[] original) {
        if (original == null || original.length == 0 || Ids.allZero(original)) return original;
        if (mediaDrm.length == original.length) return mediaDrm.clone();
        byte[] value = new byte[original.length];
        System.arraycopy(mediaDrm, 0, value, 0, Math.min(mediaDrm.length, value.length));
        return value;
    }

    String ssaid() {
        if (!adIdHooked || !appSetHooked || !firebaseHooked) {
            Context ctx = appContext != null ? appContext : application();
            if (ctx != null) installAppHooks(ctx);
        }
        String value = ssaid;
        if (value != null) return value;
        synchronized (this) {
            if (ssaid != null) return ssaid;
            byte[] certMaterial = signerMaterial();
            byte[] material = certMaterial != null
                ? certMaterial : packageName.getBytes(StandardCharsets.UTF_8);
            String computed;
            try {
                computed = Ssaid.compute(ssaidKey, material);
            } catch (Exception error) {
                computed = Ids.hexLower(Arrays.copyOf(ssaidKey, 8));
            }
            // Only cache permanently once real APK signing certificates were
            // available; an early pre-attach read never poisons later callers.
            if (certMaterial != null) ssaid = computed;
            return computed;
        }
    }

    private byte[] signerMaterial() {
        Context context = appContext != null ? appContext : application();
        if (context == null) return null;
        try {
            PackageManager manager = context.getPackageManager();
            if (manager == null) return null;
            PackageInfo info = manager.getPackageInfo(packageName, PackageManager.GET_SIGNATURES);
            Signature[] signers = info.signatures;
            if ((signers == null || signers.length == 0) && Build.VERSION.SDK_INT >= 28) {
                PackageInfo signing =
                    manager.getPackageInfo(packageName, PackageManager.GET_SIGNING_CERTIFICATES);
                if (signing.signingInfo != null) {
                    signers = signing.signingInfo.getApkContentsSigners();
                }
            }
            if (signers == null || signers.length == 0) {
                return null;
            }
            byte[][] certificates = new byte[signers.length][];
            for (int index = 0; index < signers.length; index++) {
                certificates[index] = signers[index].toByteArray();
            }
            return Ssaid.material(certificates);
        } catch (Throwable error) {
            return null;
        }
    }

    static Context application() {
        try {
            Class<?> thread = Class.forName("android.app.ActivityThread");
            Method current = thread.getDeclaredMethod("currentApplication");
            current.setAccessible(true);
            return (Context) current.invoke(null);
        } catch (Throwable error) {
            return null;
        }
    }

    void hookClass(String owner, String name, Class<?>[] parameters, Kind kind) {
        try {
            hook(Class.forName(owner), name, parameters, kind);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // Optional platform class absent on this release.
        }
    }

    private boolean hookLoaded(ClassLoader loader, String owner, String name,
                               Class<?>[] parameters, Kind kind) {
        try {
            return installHook(Class.forName(owner, false, loader)
                .getDeclaredMethod(name, parameters), kind);
        } catch (ClassNotFoundException | NoSuchMethodException | LinkageError
                 | RuntimeException ignored) {
            return false;
        }
    }

    void optional(Class<?> owner, String name, Class<?>[] parameters, Kind kind) {
        try {
            installHook(owner.getDeclaredMethod(name, parameters), kind);
        } catch (NoSuchMethodException | RuntimeException ignored) {
            // Optional API absent on this release.
        }
    }

    void hook(Class<?> owner, String name, Class<?>[] parameters, Kind kind) {
        try {
            installHook(owner.getDeclaredMethod(name, parameters), kind);
        } catch (NoSuchMethodException | RuntimeException ignored) {
            // Keep installing remaining surfaces.
        }
    }

    void deoptimizeMethod(Class<?> owner, String name, Class<?>[] parameters) {
        try {
            Method target = owner.getDeclaredMethod(name, parameters);
            target.setAccessible(true);
            deoptimize(target);
        } catch (Throwable ignored) {
            // Deoptimization is best-effort.
        }
    }

    boolean installHook(Method target, Kind kind) {
        try {
            target.setAccessible(true);
            Hook callback = new Hook(this, kind, Modifier.isStatic(target.getModifiers()));
            Method receiver = Hook.class.getDeclaredMethod("invoke", Object[].class);
            Method backup = hook(target, callback, receiver);
            if (backup == null) return false;
            backup.setAccessible(true);
            callback.backup = backup;
            synchronized (installed) {
                installed.add(callback);
            }
            return true;
        } catch (NoSuchMethodException | RuntimeException ignored) {
            return false;
        }
    }

    private static String[] strings(JSONObject plan, String key) {
        JSONArray array = plan.optJSONArray(key);
        if (array == null || array.length() == 0) return new String[] { "" };
        String[] values = new String[array.length()];
        for (int index = 0; index < array.length(); index++) values[index] = array.optString(index);
        return values;
    }

    enum Kind {
        SSAID, SSAID_USER, GLOBAL_SETTING, GLOBAL_SETTING_USER, GLOBAL_INT,
        CONTENT_CALL, CLIENT_CALL, CONTENT_QUERY, SERIAL, MEDIA_DRM,
        IMEI, IMEI_SLOT, MEID, MEID_SLOT, DEVICE_ID, DEVICE_ID_SLOT,
        IMSI, IMSI_SUB, ICCID, ICCID_SLOT, ICCID_SUB, CARD_STRING, NAI, NAI_SLOT, EID,
        TAC, TAC_SLOT, MANUFACTURER_CODE, MANUFACTURER_CODE_SLOT,
        WIFI_MAC, BLUETOOTH_MAC, BLUETOOTH_NAME, NETWORK_MAC, MLO_STA_MAC,
        SENSOR_ID, STORAGE_UUID, STORAGE_MEDIA_VOLUME, MEDIA_GENERATION, MEDIA_VERSION,
        WEBVIEW_DEFAULT_UA, WEBVIEW_LOAD, WEBVIEW_SETTINGS,
        WEBVIEW_METADATA_SET, WEBVIEW_METADATA_GET,
        ADVERTISING_ID, APPSET_ID, FIREBASE_ID, APP_ATTACH, APP_CREATE
    }

    public static final class Hook {
        private final IdentityHooks policy;
        private final Kind kind;
        final boolean isStatic;
        volatile Method backup;

        Hook(IdentityHooks policy, Kind kind, boolean isStatic) {
            this.policy = policy;
            this.kind = kind;
            this.isStatic = isStatic;
        }

        public Object invoke(Object[] args) throws Throwable {
            return IdentityDispatch.handle(policy, this, kind, args);
        }

        Object callWith(Object[] args, int index, Object value) throws Throwable {
            Object[] copy = args.clone();
            if (index >= 0 && index < copy.length) copy[index] = value;
            return call(copy);
        }

        Object call(Object[] args) throws Throwable {
            Method original = backup;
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
