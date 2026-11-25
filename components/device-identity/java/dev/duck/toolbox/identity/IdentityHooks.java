// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import android.app.Application;
import android.content.ContentResolver;
import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.hardware.Sensor;
import android.media.MediaDrm;
import android.net.MacAddress;
import android.os.Build;
import android.os.storage.StorageVolume;
import android.provider.MediaStore;
import android.provider.Settings;
import android.telephony.SubscriptionInfo;
import android.telephony.UiccCardInfo;
import android.telephony.UiccPortInfo;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.util.Log;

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
import java.util.Map;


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
    /** Must match `duck_identity::CONTRACT`; unknown versions are ignored. */
    private static final int CONTRACT = 1;
    private static final String ANDROID_ID = "android_id";
    private static final String DRM_DEVICE_UNIQUE_ID = "deviceUniqueId";

    private static final Class<?>[] NO_ARGS = new Class<?>[0];
    private static final Class<?>[] INT_ARG = new Class<?>[] { int.class };

    private static native Method hook(Method target, Object owner, Method callback);

    private static native boolean installVulkan(byte[] deviceUuid, byte[] driverUuid,
                                                byte[] pipelineUuid);

    private final String packageName;
    private final byte[] ssaidKey;
    private final byte[] mediaDrm;
    private final String serial;
    private final String tac;
    private final String[] imei;
    private final String[] meid;
    private final String[] imsi;
    private final String[] iccid;
    private final String eid;
    private final String advertisingId;
    private final String appsetId;
    private final String firebaseId;
    private final String wifiMac;
    private final String bluetoothMac;
    private final String webviewUserAgent;
    private final byte[] macKey;
    private final byte[] sensorKey;
    private final byte[] storageKey;
    private final byte[] mediaStoreKey;
    private final String webviewModel;
    private final String webviewPlatformVersion;
    private final String webviewFullVersion;
    private final byte[] vulkanDeviceUuid;
    private final byte[] vulkanDriverUuid;
    private final byte[] vulkanPipelineUuid;
    private final long mediaStoreGeneration;
    private final List<Hook> installed = new ArrayList<>();
    private volatile String ssaid;
    private volatile boolean gmsAttempted;
    private volatile boolean webviewMetadataAttempted;
    private volatile Object webviewMetadata;
    private volatile Method webviewSetMetadata;
    private volatile Method webviewGetMetadata;
    private volatile Method firebaseForResult;

    private IdentityHooks(JSONObject plan) {
        packageName = plan.optString("package_name");
        ssaidKey = hex(plan.optString("ssaid_key"));
        mediaDrm = hex(plan.optString("media_drm"));
        serial = plan.optString("serial");
        tac = plan.optString("tac");
        imei = strings(plan, "imei");
        meid = strings(plan, "meid");
        imsi = strings(plan, "imsi");
        iccid = strings(plan, "iccid");
        eid = plan.optString("eid");
        advertisingId = plan.optString("advertising_id");
        appsetId = plan.optString("appset_id");
        firebaseId = plan.optString("firebase_id");
        wifiMac = plan.optString("mac");
        bluetoothMac = plan.optString("bluetooth_mac");
        webviewUserAgent = plan.optString("webview_user_agent");
        macKey = hex(plan.optString("mac_key"));
        sensorKey = hex(plan.optString("sensor_key"));
        storageKey = hex(plan.optString("storage_key"));
        mediaStoreKey = hex(plan.optString("media_store_key"));
        webviewModel = plan.optString("webview_model");
        webviewPlatformVersion = plan.optString("webview_platform_version");
        webviewFullVersion = plan.optString("webview_full_version");
        vulkanDeviceUuid = hex(plan.optString("vulkan_device_uuid"));
        vulkanDriverUuid = hex(plan.optString("vulkan_driver_uuid"));
        vulkanPipelineUuid = hex(plan.optString("vulkan_pipeline_uuid"));
        mediaStoreGeneration = plan.optLong("media_store_generation");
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
                    "Landroid/provider/Settings$Secure;");
            }
            JSONObject parsed = new JSONObject(json);
            if (parsed.optInt("version", 0) != CONTRACT) {
                Log.w(TAG, "unsupported identity plan version");
                return 0;
            }
            IdentityHooks policy = new IdentityHooks(parsed);
            policy.installSettings();
            policy.installBuild();
            policy.installMediaDrm();
            policy.installTelephony();
            policy.installNetwork();
            policy.installAdvertising();
            policy.installSensors();
            policy.installStorage();
            policy.installWebView();
            policy.installApplication();
            policy.installVulkan();
            policy.installWebViewMetadata(application());
            policy.installGms(application());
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
        hookClass("android.telephony.SubscriptionInfo", "getIccId", NO_ARGS, Kind.ICCID_SLOT);
        hookClass("android.telephony.UiccCardInfo", "getIccId", NO_ARGS, Kind.ICCID_SLOT);
        hookClass("android.telephony.UiccCardInfo", "getEid", NO_ARGS, Kind.EID);
        hookClass("android.telephony.UiccPortInfo", "getIccId", NO_ARGS, Kind.ICCID_SLOT);
        hookClass("android.telephony.euicc.EuiccManager", "getEid", NO_ARGS, Kind.EID);
    }

    private void hookClass(String owner, String name, Class<?>[] parameters, Kind kind) {
        try {
            hook(Class.forName(owner), name, parameters, kind);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // The class or method is absent on this release.
        }
    }

    private void installNetwork() {
        try {
            hook(Class.forName("android.net.wifi.WifiInfo"), "getMacAddress", NO_ARGS, Kind.WIFI_MAC);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // Wi-Fi is optional on some form factors.
        }
        try {
            hook(Class.forName("android.bluetooth.BluetoothAdapter"), "getAddress", NO_ARGS,
                Kind.BLUETOOTH_MAC);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // Bluetooth is optional on some form factors.
        }
        try {
            hook(Class.forName("java.net.NetworkInterface"), "getHardwareAddress", NO_ARGS,
                Kind.NETWORK_MAC);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // NetworkInterface is part of the boot classpath; keep other hooks.
        }
        try {
            hook(Class.forName("android.net.wifi.MloLink"), "getStaMacAddress", NO_ARGS,
                Kind.MLO_STA_MAC);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // Multi-link Wi-Fi is only present on newer releases.
        }
    }

    private void installAdvertising() {
        if (advertisingId.isEmpty()) return;
        try {
            hook(Class.forName("android.adservices.adid.AdId"), "getAdId", NO_ARGS,
                Kind.ADVERTISING_ID);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // AdServices exists only on newer releases.
        }
    }

    private void installSensors() {
        hook(Sensor.class, "getId", NO_ARGS, Kind.SENSOR_ID);
    }

    private void installStorage() {
        hook(StorageVolume.class, "getUuid", NO_ARGS, Kind.STORAGE_UUID);
        hook(MediaStore.class, "getGeneration",
            new Class<?>[] { Context.class, String.class }, Kind.MEDIA_GENERATION);
        hook(MediaStore.class, "getVersion", new Class<?>[] { Context.class },
            Kind.MEDIA_VERSION);
        hook(MediaStore.class, "getVersion",
            new Class<?>[] { Context.class, String.class }, Kind.MEDIA_VERSION);
    }

    private void installWebView() {
        // WebSettings is abstract; the provider-specific implementation is
        // configured whenever the app obtains the settings object.
        hook(WebView.class, "getSettings", NO_ARGS, Kind.WEBVIEW_SETTINGS);
        hook(WebView.class, "loadUrl", new Class<?>[] { String.class }, Kind.WEBVIEW_LOAD);
        hook(WebView.class, "loadUrl", new Class<?>[] { String.class, Map.class },
            Kind.WEBVIEW_LOAD);
        optional(WebView.class, "loadData", new Class<?>[] {
            String.class, String.class, String.class
        }, Kind.WEBVIEW_LOAD);
        optional(WebView.class, "loadDataWithBaseURL", new Class<?>[] {
            String.class, String.class, String.class, String.class, String.class
        }, Kind.WEBVIEW_LOAD);
        optional(WebView.class, "postUrl", new Class<?>[] { String.class, byte[].class },
            Kind.WEBVIEW_LOAD);
    }

    private void installVulkan() {
        if (vulkanDeviceUuid.length != 16 || vulkanDriverUuid.length != 16
            || vulkanPipelineUuid.length != 16) {
            return;
        }
        try {
            installVulkan(vulkanDeviceUuid, vulkanDriverUuid, vulkanPipelineUuid);
        } catch (Throwable ignored) {
            // Vulkan may not be present or the loader may reject the hook.
        }
    }

    private void installWebViewMetadata(Context context) {
        if (context == null || webviewMetadataAttempted) return;
        synchronized (this) {
            if (webviewMetadataAttempted) return;
            webviewMetadataAttempted = true;
        }
        ClassLoader loader = context.getClassLoader();
        if (loader == null) return;
        try {
            Class<?> compat = Class.forName("androidx.webkit.WebSettingsCompat", false, loader);
            Class<?> metadataClass =
                Class.forName("androidx.webkit.UserAgentMetadata", false, loader);
            Object metadata = buildWebViewMetadata(loader);
            if (metadata == null) return;
            Method set = compat.getMethod(
                "setUserAgentMetadata", WebSettings.class, metadataClass);
            Method get = compat.getMethod("getUserAgentMetadata", WebSettings.class);
            webviewMetadata = metadata;
            webviewSetMetadata = set;
            webviewGetMetadata = get;
            hook(set, Kind.WEBVIEW_METADATA_SET);
            hook(get, Kind.WEBVIEW_METADATA_GET);
        } catch (ClassNotFoundException | NoSuchMethodException | LinkageError
                 | RuntimeException ignored) {
            // AndroidX WebKit is optional and may be obfuscated by the host.
        }
    }

    private Object buildWebViewMetadata(ClassLoader loader) {
        try {
            String full = webviewFullVersion.isEmpty()
                ? "140.0.7339.207" : webviewFullVersion;
            String major = full.split("\\.")[0];
            Class<?> brandBuilder = Class.forName(
                "androidx.webkit.UserAgentMetadata$BrandVersion$Builder", false, loader);
            Object chromium = brand(brandBuilder, "Chromium", major, full);
            Object grease = brand(brandBuilder, "Not_A Brand", "99", "99.0.0.0");
            Class<?> builderClass =
                Class.forName("androidx.webkit.UserAgentMetadata$Builder", false, loader);
            Object builder = builderClass.getConstructor().newInstance();
            builderClass.getMethod("setBrandVersionList", List.class)
                .invoke(builder, Arrays.asList(chromium, grease));
            builderClass.getMethod("setFullVersion", String.class).invoke(builder, full);
            builderClass.getMethod("setPlatform", String.class).invoke(builder, "Android");
            builderClass.getMethod("setPlatformVersion", String.class).invoke(builder,
                webviewPlatformVersion.isEmpty() ? "17.0.0" : webviewPlatformVersion);
            builderClass.getMethod("setArchitecture", String.class).invoke(builder, "");
            builderClass.getMethod("setModel", String.class).invoke(builder,
                webviewModel.isEmpty() ? "Pixel 7" : webviewModel);
            builderClass.getMethod("setMobile", boolean.class).invoke(builder, true);
            builderClass.getMethod("setBitness", int.class).invoke(builder, 0);
            return builderClass.getMethod("build").invoke(builder);
        } catch (ReflectiveOperationException | LinkageError | RuntimeException ignored) {
            return null;
        }
    }

    private static Object brand(Class<?> builderClass, String name, String major, String full)
            throws ReflectiveOperationException {
        Object builder = builderClass.getConstructor().newInstance();
        builderClass.getMethod("setBrand", String.class).invoke(builder, name);
        builderClass.getMethod("setMajorVersion", String.class).invoke(builder, major);
        builderClass.getMethod("setFullVersion", String.class).invoke(builder, full);
        return builderClass.getMethod("build").invoke(builder);
    }

    private void applyWebViewMetadata(WebSettings settings) {
        if (settings == null) return;
        if (webviewMetadata == null || webviewSetMetadata == null) {
            installWebViewMetadata(application());
        }
        Method set = webviewSetMetadata;
        Object metadata = webviewMetadata;
        if (set == null || metadata == null) return;
        try {
            set.invoke(null, settings, metadata);
        } catch (Throwable ignored) {
            // The provider may not expose the USER_AGENT_METADATA feature.
        }
    }

    private void installApplication() {
        // Providers such as FirebaseInitProvider run before Application.onCreate;
        // attaching early keeps SDK-owned identifiers from being read first.
        hook(Application.class, "attachBaseContext", new Class<?>[] { Context.class },
            Kind.APP_ATTACH);
        hook(Application.class, "onCreate", NO_ARGS, Kind.APP_CREATE);
    }

    private void installGms(Context context) {
        if (context == null || gmsAttempted) return;
        synchronized (this) {
            if (gmsAttempted) return;
            gmsAttempted = true;
        }
        installWebViewMetadata(context);
        ClassLoader loader = context.getClassLoader();
        if (loader == null) return;
        if (!advertisingId.isEmpty()) {
            hookLoaded(loader, "com.google.android.gms.ads.identifier.AdvertisingIdClient$Info",
                "getId", NO_ARGS, Kind.ADVERTISING_ID);
        }
        if (!appsetId.isEmpty()) {
            hookLoaded(loader, "com.google.android.gms.appset.AppSetIdInfo", "getId", NO_ARGS,
                Kind.APPSET_ID);
        }
        if (!firebaseId.isEmpty()) {
            try {
                Class<?> tasks = Class.forName("com.google.android.gms.tasks.Tasks", false, loader);
                Class<?> installations = Class.forName(
                    "com.google.firebase.installations.FirebaseInstallations", false, loader);
                Method forResult = tasks.getMethod("forResult", Object.class);
                firebaseForResult = forResult;
                hook(installations, "getId", NO_ARGS, Kind.FIREBASE_ID);
            } catch (ClassNotFoundException | NoSuchMethodException | LinkageError
                     | RuntimeException ignored) {
                // Firebase SDK not present; advertising/app-set hooks stay active.
            }
        }
    }

    private void hookLoaded(ClassLoader loader, String owner, String name, Class<?>[] parameters,
                            Kind kind) {
        try {
            hook(Class.forName(owner, false, loader), name, parameters, kind);
        } catch (ClassNotFoundException | LinkageError | RuntimeException ignored) {
            // The library is not part of this application.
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

    private static byte[] parseMac(String value) {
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

    private byte[] mac(String value) {
        return parseMac(value);
    }

    private String macSetting(String name) {
        try {
            switch (name) {
                case "bluetooth_address":
                    return bluetoothMac.isEmpty() ? null : bluetoothMac;
                case "bluetooth_address_2":
                    return macKey.length == 32
                        ? Ids.macText(Ids.mac(macKey, "bluetooth-address-2")) : null;
                default:
                    return null;
            }
        } catch (Throwable ignored) {
            return null;
        }
    }

    private Object firebaseTask() {
        Method method = firebaseForResult;
        if (method == null || firebaseId.isEmpty()) return null;
        try {
            return method.invoke(null, firebaseId);
        } catch (Throwable ignored) {
            return null;
        }
    }

    private byte[] mediaDrm(byte[] original) {
        if (original == null || original.length == 0 || allZero(original)) return original;
        if (mediaDrm.length == original.length) return mediaDrm;
        byte[] value = new byte[original.length];
        System.arraycopy(mediaDrm, 0, value, 0, Math.min(mediaDrm.length, value.length));
        return value;
    }

    private String ssaid() {
        if (!gmsAttempted) installGms(application());
        String value = ssaid;
        if (value != null) return value;
        synchronized (this) {
            if (ssaid == null) {
                byte[] material = signerMaterial();
                try {
                    ssaid = Ssaid.compute(ssaidKey, material);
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
            // AOSP's SettingsProvider reads the calling package with GET_SIGNATURES
            // and hashes PackageInfo.signatures; mirror that exact surface.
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
                return packageName.getBytes(StandardCharsets.UTF_8);
            }
            byte[][] certificates = new byte[signers.length][];
            for (int index = 0; index < signers.length; index++) {
                certificates[index] = signers[index].toByteArray();
            }
            return Ssaid.material(certificates);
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

    private static boolean allZero(byte[] value) {
        for (byte item : value) {
            if (item != 0) return false;
        }
        return true;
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
        ICCID_SLOT,
        EID,
        TAC,
        TAC_SLOT,
        WIFI_MAC,
        BLUETOOTH_MAC,
        NETWORK_MAC,
        MLO_STA_MAC,
        SENSOR_ID,
        STORAGE_UUID,
        MEDIA_GENERATION,
        MEDIA_VERSION,
        WEBVIEW_LOAD,
        WEBVIEW_SETTINGS,
        WEBVIEW_METADATA_SET,
        WEBVIEW_METADATA_GET,
        ADVERTISING_ID,
        APPSET_ID,
        FIREBASE_ID,
        APP_ATTACH,
        APP_CREATE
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
                    if (args.length >= 2 && args[0] != null && args[1] instanceof String) {
                        String name = (String) args[1];
                        if (ANDROID_ID.equals(name)) return policy.ssaid();
                        String mac = policy.macSetting(name);
                        if (mac != null && !mac.isEmpty()) {
                            Object original = call(args);
                            if (!(original instanceof String)) return original;
                            String value = (String) original;
                            return value.isEmpty() || "unknown".equals(value) || isZero(value)
                                ? value : mac;
                        }
                    }
                    return call(args);
                case SSAID_USER:
                    if (args.length >= 2 && args[0] != null && args[1] instanceof String) {
                        String name = (String) args[1];
                        if (ANDROID_ID.equals(name)) return policy.ssaid();
                        String mac = policy.macSetting(name);
                        if (mac != null && !mac.isEmpty()) {
                            Object original = call(args);
                            if (!(original instanceof String)) return original;
                            String value = (String) original;
                            return value.isEmpty() || "unknown".equals(value) || isZero(value)
                                ? value : mac;
                        }
                    }
                    return call(args);
                case SERIAL: {
                    Object original = call(args);
                    if (!(original instanceof String)) return original;
                    String value = (String) original;
                    // API 29+ deliberately returns "unknown" even to callers
                    // that are allowed to ask. Preserve it instead of making an
                    // otherwise-placeholder field look like a real serial.
                    if (value.isEmpty() || "unknown".equals(value) || isZero(value)) return value;
                    return policy.serial;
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
                case ICCID_SLOT: {
                    Object original = call(args);
                    if (!(original instanceof String)) return original;
                    String value = (String) original;
                    if (value.isEmpty() || "unknown".equals(value) || isZero(value)) return value;
                    int slot = 0;
                    try {
                        if (args[0] instanceof SubscriptionInfo) {
                            slot = ((SubscriptionInfo) args[0]).getSimSlotIndex();
                        } else if (args[0] instanceof UiccCardInfo) {
                            slot = ((UiccCardInfo) args[0]).getPhysicalSlotIndex();
                        } else if (args[0] instanceof UiccPortInfo) {
                            slot = ((UiccPortInfo) args[0]).getLogicalSlotIndex();
                        }
                    } catch (Throwable ignored) {
                        slot = 0;
                    }
                    return policy.iccid(slot);
                }
                case EID: {
                    Object original = call(args);
                    if (!(original instanceof String)) return original;
                    String value = (String) original;
                    return value.isEmpty() || "unknown".equals(value) || isZero(value)
                        || policy.eid.isEmpty() ? value : policy.eid;
                }
                case IMSI:
                    return text(call(args), policy.imsi(0));
                case ICCID:
                    return text(call(args), policy.iccid(0));
                case TAC:
                    return text(call(args), policy.tac);
                case TAC_SLOT:
                    return text(call(args), policy.tac);
                case WIFI_MAC: {
                    Object original = call(args);
                    if (!(original instanceof String) || policy.wifiMac.isEmpty()) return original;
                    String value = (String) original;
                    return value.isEmpty() || "unknown".equals(value) || isZero(value)
                        ? value : policy.wifiMac;
                }
                case BLUETOOTH_MAC: {
                    Object original = call(args);
                    if (!(original instanceof String) || policy.bluetoothMac.isEmpty()) return original;
                    String value = (String) original;
                    return value.isEmpty() || "unknown".equals(value) || isZero(value)
                        ? value : policy.bluetoothMac;
                }
                case NETWORK_MAC: {
                    Object original = call(args);
                    if (!(original instanceof byte[])) return original;
                    byte[] value = (byte[]) original;
                    if (value.length == 0) return value;
                    String name = "";
                    try {
                        name = ((java.net.NetworkInterface) args[0]).getName();
                    } catch (Throwable ignored) {
                        return value;
                    }
                    if (name == null || name.startsWith("lo")) return value;
                    try {
                        if ("wlan0".equals(name)) {
                            byte[] aligned = policy.mac(policy.wifiMac);
                            if (aligned != null) return aligned;
                        }
                        if (name.startsWith("bt-pan") || name.startsWith("bnep")) {
                            byte[] aligned = policy.mac(policy.bluetoothMac);
                            if (aligned != null) return aligned;
                        }
                        return Ids.mac(policy.macKey, name);
                    } catch (Throwable ignored) {
                        return value;
                    }
                }
                case MLO_STA_MAC: {
                    Object original = call(args);
                    if (!(original instanceof MacAddress)) return original;
                    try {
                        int link = ((android.net.wifi.MloLink) args[0]).getLinkId();
                        return MacAddress.fromBytes(
                            Ids.mac(policy.macKey, "mlo-link-" + link));
                    } catch (Throwable ignored) {
                        return original;
                    }
                }
                case SENSOR_ID: {
                    Object original = call(args);
                    if (!(original instanceof Integer)) return original;
                    int value = (Integer) original;
                    if (value <= 0) return original;
                    try {
                        Sensor sensor = (Sensor) args[0];
                        String material = safe(sensor.getName()) + "|" + sensor.getType() + "|"
                            + safe(sensor.getVendor()) + "|" + safe(sensor.getStringType()) + "|"
                            + value;
                        return Ids.sensorId(policy.sensorKey, material);
                    } catch (Throwable ignored) {
                        return original;
                    }
                }
                case STORAGE_UUID: {
                    Object original = call(args);
                    if (!(original instanceof String)) return original;
                    String value = (String) original;
                    if (value.isEmpty() || "unknown".equals(value)) return value;
                    try {
                        return Ids.volumeUuid(policy.storageKey, value);
                    } catch (Throwable ignored) {
                        return value;
                    }
                }
                case MEDIA_GENERATION: {
                    Object original = call(args);
                    if (!(original instanceof Long)) return original;
                    long value = (Long) original;
                    if (value < 0) return value;
                    try {
                        String volume = args.length > 1 && args[1] instanceof String
                            ? (String) args[1] : "";
                        if (volume.isEmpty()) {
                            return policy.mediaStoreGeneration > 0
                                ? policy.mediaStoreGeneration : value;
                        }
                        return Ids.positiveLong(policy.storageKey, volume);
                    } catch (Throwable ignored) {
                        return value;
                    }
                }
                case MEDIA_VERSION: {
                    Object original = call(args);
                    if (!(original instanceof String)) return original;
                    String value = (String) original;
                    if (value.isEmpty()) return value;
                    String volume = args.length > 1 && args[1] instanceof String
                        ? (String) args[1] : "external_primary";
                    try {
                        return Ids.hex16(policy.mediaStoreKey, volume);
                    } catch (Throwable ignored) {
                        return value;
                    }
                }
                case WEBVIEW_METADATA_SET: {
                    Object metadata = policy.webviewMetadata;
                    return metadata == null ? call(args) : callWith(args, 1, metadata);
                }
                case WEBVIEW_METADATA_GET: {
                    Object metadata = policy.webviewMetadata;
                    return metadata == null ? call(args) : metadata;
                }
                case WEBVIEW_SETTINGS: {
                    Object result = call(args);
                    if (result instanceof WebSettings && !policy.webviewUserAgent.isEmpty()) {
                        try {
                            WebSettings settings = (WebSettings) result;
                            settings.setUserAgentString(policy.webviewUserAgent);
                            policy.applyWebViewMetadata(settings);
                        } catch (Throwable ignored) {
                            // Some providers reject changes before initialization.
                        }
                    }
                    return result;
                }
                case WEBVIEW_LOAD:
                    if (args.length > 0 && args[0] instanceof WebView
                        && !policy.webviewUserAgent.isEmpty()) {
                        try {
                            WebSettings settings = ((WebView) args[0]).getSettings();
                            settings.setUserAgentString(policy.webviewUserAgent);
                            policy.applyWebViewMetadata(settings);
                        } catch (Throwable ignored) {
                            // A WebView without settings still loads with its own UA.
                        }
                    }
                    return call(args);
                case ADVERTISING_ID: {
                    Object original = call(args);
                    if (!(original instanceof String)) return original;
                    String value = (String) original;
                    return value.isEmpty() || "unknown".equals(value) || isZeroId(value)
                        || policy.advertisingId.isEmpty() ? value : policy.advertisingId;
                }
                case APPSET_ID: {
                    Object original = call(args);
                    if (!(original instanceof String)) return original;
                    String value = (String) original;
                    return value.isEmpty() || "unknown".equals(value) || isZeroId(value)
                        || policy.appsetId.isEmpty() ? value : policy.appsetId;
                }
                case FIREBASE_ID: {
                    Object task = policy.firebaseTask();
                    return task != null ? task : call(args);
                }
                case APP_ATTACH: {
                    if (args.length > 0 && args[0] instanceof Context) {
                        try {
                            policy.installGms((Context) args[0]);
                            policy.installWebViewMetadata((Context) args[0]);
                        } catch (Throwable ignored) {
                            // Identity setup must never abort application startup.
                        }
                    }
                    return call(args);
                }
                case APP_CREATE: {
                    try {
                        policy.installGms(args.length > 0 && args[0] instanceof Context
                            ? (Context) args[0] : null);
                    } catch (Throwable ignored) {
                        // Identity setup must never abort application startup.
                    }
                    return call(args);
                }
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
            return value.isEmpty() || "unknown".equals(value) || isZero(value)
                || replacement == null || replacement.isEmpty() ? value : replacement;
        }

        private Object callWith(Object[] args, int index, Object value) throws Throwable {
            Object[] copy = args.clone();
            if (index >= 0 && index < copy.length) copy[index] = value;
            return call(copy);
        }

        private static boolean isZeroId(String value) {
            for (int index = 0; index < value.length(); index++) {
                char item = value.charAt(index);
                if (item != '0' && item != '-') return false;
            }
            return true;
        }

        private static String safe(String value) {
            return value == null ? "" : value;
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
