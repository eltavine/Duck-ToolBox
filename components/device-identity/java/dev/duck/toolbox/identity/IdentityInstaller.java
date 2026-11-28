// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import android.app.Application;
import android.content.ContentProviderClient;
import android.content.ContentResolver;
import android.content.Context;
import android.hardware.Sensor;
import android.media.MediaDrm;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.os.storage.StorageVolume;
import android.provider.MediaStore;
import android.provider.Settings;
import android.webkit.WebSettings;
import android.webkit.WebView;

import java.util.Map;

/**
 * Registers framework and SDK method hooks on behalf of {@link IdentityHooks}.
 */
final class IdentityInstaller {
    private static final Class<?>[] NO_ARGS = new Class<?>[0];
    private static final Class<?>[] INT_ARG = new Class<?>[] { int.class };

    private IdentityInstaller() {}

    static void installAll(IdentityHooks policy) {
        installSettings(policy);
        installContent(policy);
        policy.hook(Build.class, "getSerial", NO_ARGS, IdentityHooks.Kind.SERIAL);
        policy.hook(MediaDrm.class, "getPropertyByteArray", new Class<?>[] { String.class },
            IdentityHooks.Kind.MEDIA_DRM);
        installTelephony(policy);
        installNetwork(policy);
        if (!policy.advertisingId.isEmpty()) {
            policy.hookClass("android.adservices.adid.AdId", "getAdId", NO_ARGS,
                IdentityHooks.Kind.ADVERTISING_ID);
        }
        policy.hook(Sensor.class, "getId", NO_ARGS, IdentityHooks.Kind.SENSOR_ID);
        installStorage(policy);
        installWebView(policy);
        installApplication(policy);
    }

    private static void installSettings(IdentityHooks policy) {
        policy.hook(Settings.Secure.class, "getString",
            new Class<?>[] { ContentResolver.class, String.class }, IdentityHooks.Kind.SSAID);
        policy.optional(Settings.Secure.class, "getStringForUser",
            new Class<?>[] { ContentResolver.class, String.class, int.class },
            IdentityHooks.Kind.SSAID_USER);
        policy.deoptimizeMethod(Settings.Secure.class, "getString",
            new Class<?>[] { ContentResolver.class, String.class });
        // Legacy Settings.System.ANDROID_ID redirects into Settings.Secure;
        // deoptimizing prevents ART from inlining past getStringForUser.
        policy.deoptimizeMethod(Settings.System.class, "getString",
            new Class<?>[] { ContentResolver.class, String.class });

        if (!policy.deviceName.isEmpty() || policy.bootCount > 0) {
            policy.hook(Settings.Global.class, "getString",
                new Class<?>[] { ContentResolver.class, String.class },
                IdentityHooks.Kind.GLOBAL_SETTING);
            policy.optional(Settings.Global.class, "getStringForUser",
                new Class<?>[] { ContentResolver.class, String.class, int.class },
                IdentityHooks.Kind.GLOBAL_SETTING_USER);
            policy.deoptimizeMethod(Settings.Global.class, "getString",
                new Class<?>[] { ContentResolver.class, String.class });
        }
        if (policy.bootCount > 0) {
            policy.hook(Settings.Global.class, "getInt",
                new Class<?>[] { ContentResolver.class, String.class },
                IdentityHooks.Kind.GLOBAL_INT);
            policy.hook(Settings.Global.class, "getInt",
                new Class<?>[] { ContentResolver.class, String.class, int.class },
                IdentityHooks.Kind.GLOBAL_INT);
        }
    }

    private static void installContent(IdentityHooks policy) {
        policy.hook(ContentResolver.class, "call",
            new Class<?>[] { Uri.class, String.class, String.class, Bundle.class },
            IdentityHooks.Kind.CONTENT_CALL);
        policy.optional(ContentResolver.class, "call",
            new Class<?>[] { String.class, String.class, String.class, Bundle.class },
            IdentityHooks.Kind.CONTENT_CALL);
        // On API 26+, all ContentResolver.query overloads funnel through the
        // canonical Bundle overload. Deoptimize delegating wrappers so ART
        // AOT/JIT does not inline past our hook.
        policy.hook(ContentResolver.class, "query",
            new Class<?>[] { Uri.class, String[].class, Bundle.class, CancellationSignal.class },
            IdentityHooks.Kind.CONTENT_QUERY);
        policy.deoptimizeMethod(ContentResolver.class, "query",
            new Class<?>[] {
                Uri.class, String[].class, String.class, String[].class, String.class
            });
        policy.deoptimizeMethod(ContentResolver.class, "query",
            new Class<?>[] {
                Uri.class, String[].class, String.class, String[].class, String.class,
                CancellationSignal.class
            });
        // Cover callers that acquire a ContentProviderClient directly instead
        // of going through ContentResolver.call / ContentResolver.query.
        policy.optional(ContentProviderClient.class, "call",
            new Class<?>[] { String.class, String.class, Bundle.class },
            IdentityHooks.Kind.CLIENT_CALL);
        policy.optional(ContentProviderClient.class, "call",
            new Class<?>[] { String.class, String.class, String.class, Bundle.class },
            IdentityHooks.Kind.CLIENT_CALL);
        policy.optional(ContentProviderClient.class, "query",
            new Class<?>[] { Uri.class, String[].class, Bundle.class, CancellationSignal.class },
            IdentityHooks.Kind.CONTENT_QUERY);
        policy.deoptimizeMethod(ContentProviderClient.class, "query",
            new Class<?>[] {
                Uri.class, String[].class, String.class, String[].class, String.class
            });
        policy.deoptimizeMethod(ContentProviderClient.class, "query",
            new Class<?>[] {
                Uri.class, String[].class, String.class, String[].class, String.class,
                CancellationSignal.class
            });
    }

    private static void installTelephony(IdentityHooks policy) {
        try {
            Class<?> telephony = Class.forName("android.telephony.TelephonyManager");
            policy.hook(telephony, "getImei", NO_ARGS, IdentityHooks.Kind.IMEI);
            policy.hook(telephony, "getImei", INT_ARG, IdentityHooks.Kind.IMEI_SLOT);
            policy.hook(telephony, "getMeid", NO_ARGS, IdentityHooks.Kind.MEID);
            policy.hook(telephony, "getMeid", INT_ARG, IdentityHooks.Kind.MEID_SLOT);
            policy.hook(telephony, "getDeviceId", NO_ARGS, IdentityHooks.Kind.DEVICE_ID);
            policy.hook(telephony, "getDeviceId", INT_ARG, IdentityHooks.Kind.DEVICE_ID_SLOT);
            policy.hook(telephony, "getSubscriberId", NO_ARGS, IdentityHooks.Kind.IMSI);
            policy.optional(telephony, "getSubscriberId", INT_ARG, IdentityHooks.Kind.IMSI_SUB);
            policy.hook(telephony, "getSimSerialNumber", NO_ARGS, IdentityHooks.Kind.ICCID);
            policy.optional(telephony, "getSimSerialNumber", INT_ARG, IdentityHooks.Kind.ICCID_SUB);
            policy.optional(telephony, "getPrimaryImei", NO_ARGS, IdentityHooks.Kind.IMEI);
            policy.optional(telephony, "getSerial", NO_ARGS, IdentityHooks.Kind.SERIAL);
            policy.optional(telephony, "getTypeAllocationCode", NO_ARGS, IdentityHooks.Kind.TAC);
            policy.optional(telephony, "getTypeAllocationCode", INT_ARG,
                IdentityHooks.Kind.TAC_SLOT);
            policy.optional(telephony, "getManufacturerCode", NO_ARGS,
                IdentityHooks.Kind.MANUFACTURER_CODE);
            policy.optional(telephony, "getManufacturerCode", INT_ARG,
                IdentityHooks.Kind.MANUFACTURER_CODE_SLOT);
            policy.optional(telephony, "getNai", NO_ARGS, IdentityHooks.Kind.NAI);
            policy.optional(telephony, "getNai", INT_ARG, IdentityHooks.Kind.NAI_SLOT);
        } catch (ClassNotFoundException | LinkageError ignored) {
            // Devices without a telephony stack still keep the other hooks.
        }
        policy.hookClass("android.telephony.SubscriptionInfo", "getIccId", NO_ARGS,
            IdentityHooks.Kind.ICCID_SLOT);
        policy.hookClass("android.telephony.SubscriptionInfo", "getCardString", NO_ARGS,
            IdentityHooks.Kind.CARD_STRING);
        policy.hookClass("android.telephony.UiccCardInfo", "getIccId", NO_ARGS,
            IdentityHooks.Kind.ICCID_SLOT);
        policy.hookClass("android.telephony.UiccCardInfo", "getEid", NO_ARGS,
            IdentityHooks.Kind.EID);
        policy.hookClass("android.telephony.UiccPortInfo", "getIccId", NO_ARGS,
            IdentityHooks.Kind.ICCID_SLOT);
        policy.hookClass("android.telephony.euicc.EuiccManager", "getEid", NO_ARGS,
            IdentityHooks.Kind.EID);
    }

    private static void installNetwork(IdentityHooks policy) {
        policy.hookClass("android.net.wifi.WifiInfo", "getMacAddress", NO_ARGS,
            IdentityHooks.Kind.WIFI_MAC);
        policy.hookClass("android.bluetooth.BluetoothAdapter", "getAddress", NO_ARGS,
            IdentityHooks.Kind.BLUETOOTH_MAC);
        if (!policy.deviceName.isEmpty()) {
            policy.hookClass("android.bluetooth.BluetoothAdapter", "getName", NO_ARGS,
                IdentityHooks.Kind.BLUETOOTH_NAME);
        }
        policy.hookClass("java.net.NetworkInterface", "getHardwareAddress", NO_ARGS,
            IdentityHooks.Kind.NETWORK_MAC);
        policy.hookClass("android.net.wifi.MloLink", "getStaMacAddress", NO_ARGS,
            IdentityHooks.Kind.MLO_STA_MAC);
    }

    private static void installStorage(IdentityHooks policy) {
        policy.hook(StorageVolume.class, "getUuid", NO_ARGS, IdentityHooks.Kind.STORAGE_UUID);
        policy.optional(StorageVolume.class, "getMediaStoreVolumeName", NO_ARGS,
            IdentityHooks.Kind.STORAGE_MEDIA_VOLUME);
        policy.hook(MediaStore.class, "getGeneration",
            new Class<?>[] { Context.class, String.class }, IdentityHooks.Kind.MEDIA_GENERATION);
        policy.hook(MediaStore.class, "getVersion", new Class<?>[] { Context.class },
            IdentityHooks.Kind.MEDIA_VERSION);
        policy.hook(MediaStore.class, "getVersion",
            new Class<?>[] { Context.class, String.class }, IdentityHooks.Kind.MEDIA_VERSION);
    }

    private static void installWebView(IdentityHooks policy) {
        if (!policy.webView.enabled()) return;
        policy.hook(WebSettings.class, "getDefaultUserAgent", new Class<?>[] { Context.class },
            IdentityHooks.Kind.WEBVIEW_DEFAULT_UA);
        policy.hook(WebView.class, "getSettings", NO_ARGS, IdentityHooks.Kind.WEBVIEW_SETTINGS);
        policy.hook(WebView.class, "loadUrl", new Class<?>[] { String.class },
            IdentityHooks.Kind.WEBVIEW_LOAD);
        policy.hook(WebView.class, "loadUrl", new Class<?>[] { String.class, Map.class },
            IdentityHooks.Kind.WEBVIEW_LOAD);
        policy.optional(WebView.class, "loadData", new Class<?>[] {
            String.class, String.class, String.class
        }, IdentityHooks.Kind.WEBVIEW_LOAD);
        policy.optional(WebView.class, "loadDataWithBaseURL", new Class<?>[] {
            String.class, String.class, String.class, String.class, String.class
        }, IdentityHooks.Kind.WEBVIEW_LOAD);
        policy.optional(WebView.class, "postUrl", new Class<?>[] { String.class, byte[].class },
            IdentityHooks.Kind.WEBVIEW_LOAD);
    }

    private static void installApplication(IdentityHooks policy) {
        // In AOSP, `attachBaseContext(Context)` is declared on ContextWrapper,
        // NOT on Application; Application declares package-private `final void
        // attach(Context)` which runs before ContentProviders and onCreate.
        policy.optional(Application.class, "attach", new Class<?>[] { Context.class },
            IdentityHooks.Kind.APP_ATTACH);
        policy.hook(Application.class, "onCreate", NO_ARGS, IdentityHooks.Kind.APP_CREATE);
    }
}
