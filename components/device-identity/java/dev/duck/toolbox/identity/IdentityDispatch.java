// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import android.hardware.Sensor;
import android.net.MacAddress;
import android.os.Build;
import android.telephony.SubscriptionInfo;
import android.telephony.SubscriptionManager;
import android.telephony.TelephonyManager;
import android.telephony.UiccCardInfo;
import android.telephony.UiccPortInfo;
import android.webkit.WebSettings;
import android.webkit.WebView;

import java.net.NetworkInterface;

/**
 * Per-surface callback dispatch for {@link IdentityHooks}.
 *
 * <p>Every handler invokes the original platform implementation first whenever
 * the API enforces permissions or returns platform placeholders, preserving
 * SecurityExceptions, nulls, "unknown" and all-zero sentinels.
 */
final class IdentityDispatch {
    private static final String DRM_DEVICE_UNIQUE_ID = "deviceUniqueId";

    private IdentityDispatch() {}

    static Object handle(IdentityHooks policy, IdentityHooks.Hook hook,
                         IdentityHooks.Kind kind, Object[] args) throws Throwable {
        switch (kind) {
            case SSAID:
            case SSAID_USER:
                return handleSecureSetting(policy, hook, args);
            case GLOBAL_SETTING:
            case GLOBAL_SETTING_USER:
                return handleGlobalSetting(policy, hook, args);
            case GLOBAL_INT:
                return handleGlobalInt(policy, hook, args);
            case CONTENT_CALL:
                return IdentityContent.filterCall(policy, args, hook.call(args));
            case CLIENT_CALL:
                return IdentityContent.filterClientCall(policy, args, hook.call(args));
            case CONTENT_QUERY:
                return IdentityContent.filterQuery(policy, args, hook.call(args));
            case SERIAL:
                return replaceNonPlaceholder(hook.call(args), policy.serial);
            case MEDIA_DRM: {
                Object original = hook.call(args);
                if (!(original instanceof byte[]) || args.length < 2
                    || !DRM_DEVICE_UNIQUE_ID.equals(args[1])) {
                    return original;
                }
                return policy.mediaDrm((byte[]) original);
            }
            case IMEI:
                return replaceNonPlaceholder(hook.call(args), policy.imei(tmSlot(args)));
            case IMEI_SLOT:
                return replaceNonPlaceholder(hook.call(args), policy.imei(slot(hook, args)));
            case MEID:
                return replaceNonPlaceholder(hook.call(args), policy.meid(tmSlot(args)));
            case MEID_SLOT:
                return replaceNonPlaceholder(hook.call(args), policy.meid(slot(hook, args)));
            case DEVICE_ID: {
                Object original = hook.call(args);
                if (!(original instanceof String)) return original;
                String value = (String) original;
                int index = tmSlot(args);
                return replaceNonPlaceholder(value, value.length() == 14 && Ids.isHex(value)
                    ? policy.meid(index) : policy.imei(index));
            }
            case DEVICE_ID_SLOT: {
                Object original = hook.call(args);
                if (!(original instanceof String)) return original;
                String value = (String) original;
                int index = slot(hook, args);
                return replaceNonPlaceholder(value, value.length() == 14 && Ids.isHex(value)
                    ? policy.meid(index) : policy.imei(index));
            }
            case IMSI:
                return handleImsi(policy, args, hook.call(args), tmSlot(args));
            case IMSI_SUB:
                return handleImsi(policy, args, hook.call(args), subSlot(hook, args));
            case ICCID:
                return handleIccid(policy, hook.call(args), tmSlot(args));
            case ICCID_SUB:
                return handleIccid(policy, hook.call(args), subSlot(hook, args));
            case ICCID_SLOT:
                return handleIccid(policy, hook.call(args), objectSlot(args));
            case CARD_STRING:
                return handleCardString(policy, args, hook.call(args));
            case NAI:
                return handleNai(policy, args, hook.call(args), tmSlot(args));
            case NAI_SLOT:
                return handleNai(policy, args, hook.call(args), slot(hook, args));
            case EID:
                return replaceNonPlaceholder(hook.call(args), policy.eid);
            case TAC:
            case TAC_SLOT:
                return replaceNonPlaceholder(hook.call(args), policy.tac);
            case MANUFACTURER_CODE:
                return replaceNonPlaceholder(hook.call(args),
                    manufacturerCode(policy.meid(tmSlot(args))));
            case MANUFACTURER_CODE_SLOT:
                return replaceNonPlaceholder(hook.call(args),
                    manufacturerCode(policy.meid(slot(hook, args))));
            case WIFI_MAC:
                return replaceNonPlaceholderMac(hook.call(args), policy.wifiMac);
            case BLUETOOTH_MAC:
                return replaceNonPlaceholderMac(hook.call(args), policy.bluetoothMac);
            case BLUETOOTH_NAME:
                return replaceNonPlaceholder(hook.call(args), policy.deviceName);
            case NETWORK_MAC:
                return handleNetworkMac(policy, args, hook.call(args));
            case MLO_STA_MAC:
                return handleMloMac(policy, args, hook.call(args));
            case SENSOR_ID:
                return handleSensorId(policy, args, hook.call(args));
            case STORAGE_UUID:
                return handleStorageUuid(policy, args, hook.call(args));
            case STORAGE_MEDIA_VOLUME:
                return handleStorageMediaVolume(policy, hook.call(args));
            case MEDIA_GENERATION:
                return handleMediaGeneration(policy, args, hook.call(args));
            case MEDIA_VERSION:
                return handleMediaVersion(policy, args, hook.call(args));
            case WEBVIEW_DEFAULT_UA: {
                Object original = hook.call(args);
                if (!(original instanceof String)) return original;
                return policy.webView.rewriteDefaultUserAgent((String) original);
            }
            case WEBVIEW_METADATA_SET: {
                Object metadata = policy.webView.currentMetadata();
                return metadata == null ? hook.call(args) : hook.callWith(args, 1, metadata);
            }
            case WEBVIEW_METADATA_GET: {
                Object metadata = policy.webView.currentMetadata();
                return metadata == null ? hook.call(args) : metadata;
            }
            case WEBVIEW_SETTINGS: {
                Object result = hook.call(args);
                if (result instanceof WebSettings) {
                    policy.webView.configureSettings((WebSettings) result);
                }
                return result;
            }
            case WEBVIEW_LOAD:
                if (args.length > 0 && args[0] instanceof WebView) {
                    policy.webView.prepareLoad((WebView) args[0]);
                }
                return hook.call(args);
            case ADVERTISING_ID:
                return replaceNonZeroUuid(hook.call(args), policy.advertisingId);
            case APPSET_ID:
                return replaceNonZeroUuid(hook.call(args), policy.appsetId);
            case FIREBASE_ID: {
                Object task = policy.firebaseTask();
                return task != null ? task : hook.call(args);
            }
            case APP_ATTACH:
                return policy.onAppAttach(hook, args);
            case APP_CREATE:
                return policy.onAppCreate(hook, args);
            default:
                return hook.call(args);
        }
    }

    private static Object handleSecureSetting(IdentityHooks policy, IdentityHooks.Hook hook,
                                              Object[] args) throws Throwable {
        if (args.length >= 2 && args[0] != null && args[1] instanceof String) {
            String name = (String) args[1];
            if (IdentityHooks.ANDROID_ID.equals(name) || policy.handlesSecureSetting(name)) {
                // Call the platform getter first so foreign-user permission checks
                // (e.g. getStringForUser without INTERACT_ACROSS_USERS) and nulls
                // are preserved verbatim.
                Object original = hook.call(args);
                if (!(original instanceof String)) return original;
                String replacement = policy.replaceSecureSetting(name, (String) original);
                return replacement != null ? replacement : original;
            }
        }
        return hook.call(args);
    }

    private static Object handleGlobalSetting(IdentityHooks policy, IdentityHooks.Hook hook,
                                              Object[] args) throws Throwable {
        if (args.length >= 2 && args[0] != null && args[1] instanceof String) {
            String name = (String) args[1];
            if (policy.handlesGlobalSetting(name)) {
                Object original = hook.call(args);
                if (!(original instanceof String)) return original;
                String replacement = policy.replaceGlobalSetting(name, (String) original);
                return replacement != null ? replacement : original;
            }
        }
        return hook.call(args);
    }

    private static Object handleGlobalInt(IdentityHooks policy, IdentityHooks.Hook hook,
                                          Object[] args) throws Throwable {
        Object original = hook.call(args);
        if (policy.bootCount > 0 && original instanceof Integer && (Integer) original > 0
            && args.length >= 2 && args[0] != null && "boot_count".equals(args[1])) {
            return policy.bootCount;
        }
        return original;
    }

    private static Object handleImsi(IdentityHooks policy, Object[] args, Object original,
                                     int slot) {
        if (!(original instanceof String)) return original;
        String value = (String) original;
        if (Ids.isPlaceholder(value)) return value;
        String operator = null;
        if (policy.preserveCarrierPrefix && args.length > 0 && args[0] instanceof TelephonyManager) {
            try {
                operator = ((TelephonyManager) args[0]).getSimOperator();
            } catch (Throwable ignored) {
                operator = null;
            }
        }
        String derived = Ids.carrierImsi(value, policy.imsi(slot), operator,
            policy.preserveCarrierPrefix);
        return derived == null || derived.isEmpty() ? value : derived;
    }

    private static Object handleIccid(IdentityHooks policy, Object original, int slot) {
        if (!(original instanceof String)) return original;
        String value = (String) original;
        if (Ids.isPlaceholder(value)) return value;
        String derived = Ids.carrierIccid(value, policy.iccid(slot), policy.preserveCarrierPrefix);
        return derived == null || derived.isEmpty() ? value : derived;
    }

    private static Object handleCardString(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof String)) return original;
        String value = (String) original;
        if (Ids.isPlaceholder(value)) return value;
        if (value.length() == 32 && Ids.isDigits(value) && !policy.eid.isEmpty()) {
            return policy.eid;
        }
        if ((value.length() == 19 || value.length() == 20) && value.startsWith("89")
            && Ids.isDigits(value)) {
            return handleIccid(policy, value, objectSlot(args));
        }
        return value;
    }

    private static Object handleNai(IdentityHooks policy, Object[] args, Object original,
                                    int slot) {
        if (!(original instanceof String)) return original;
        String value = (String) original;
        if (Ids.isPlaceholder(value)) return value;
        String operator = null;
        if (policy.preserveCarrierPrefix && args.length > 0 && args[0] instanceof TelephonyManager) {
            try {
                operator = ((TelephonyManager) args[0]).getSimOperator();
            } catch (Throwable ignored) {
                operator = null;
            }
        }
        String embedded = value;
        int at = value.indexOf('@');
        if (at > 0) {
            String user = value.substring(0, at);
            if (user.length() == 16
                && (user.charAt(0) == '0' || user.charAt(0) == '1' || user.charAt(0) == '6')) {
                embedded = user.substring(1);
            } else {
                embedded = user;
            }
        }
        String imsi = Ids.carrierImsi(embedded, policy.imsi(slot), operator,
            policy.preserveCarrierPrefix);
        return Ids.rewriteNai(value, imsi);
    }

    private static Object handleNetworkMac(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof byte[])) return original;
        byte[] value = (byte[]) original;
        if (Ids.isPlaceholderMacBytes(value)) return value;
        String name;
        try {
            name = ((NetworkInterface) args[0]).getName();
        } catch (Throwable ignored) {
            return value;
        }
        if (name == null || name.startsWith("lo")) return value;
        try {
            if ("wlan0".equals(name)) {
                byte[] aligned = Ids.parseMac(policy.wifiMac);
                if (aligned != null) return aligned;
            }
            if (name.startsWith("bt-pan") || name.startsWith("bnep")) {
                if (policy.bluetoothMac.isEmpty()) return value;
                byte[] aligned = Ids.parseMac(policy.bluetoothMac);
                if (aligned != null) return aligned;
            }
            return policy.macKey.length == 32 ? Ids.mac(policy.macKey, name) : value;
        } catch (Throwable ignored) {
            return value;
        }
    }

    private static Object handleMloMac(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof MacAddress) || policy.macKey.length != 32) return original;
        try {
            int link = ((android.net.wifi.MloLink) args[0]).getLinkId();
            return MacAddress.fromBytes(Ids.mac(policy.macKey, "mlo-link-" + link));
        } catch (Throwable ignored) {
            return original;
        }
    }

    private static Object handleSensorId(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof Integer) || policy.sensorKey.length != 32) return original;
        int value = (Integer) original;
        if (value <= 0) return original;
        try {
            Sensor sensor = (Sensor) args[0];
            String material = safe(sensor.getName()) + "|" + sensor.getType() + "|"
                + safe(sensor.getVendor()) + "|" + safe(sensor.getStringType()) + "|" + value;
            return Ids.sensorId(policy.sensorKey, material);
        } catch (Throwable ignored) {
            return original;
        }
    }

    private static Object handleStorageUuid(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof String) || policy.storageKey.length != 32) return original;
        String value = (String) original;
        if (value.isEmpty() || "unknown".equals(value)) return value;
        try {
            return Ids.volumeUuid(policy.storageKey, value);
        } catch (Throwable ignored) {
            return value;
        }
    }

    /**
     * Keeps `StorageVolume.getMediaStoreVolumeName()` aligned with
     * `StorageVolume.getUuid()` for removable volumes while leaving shared
     * constants (`external_primary`, `internal`, `external`) untouched.
     */
    private static Object handleStorageMediaVolume(IdentityHooks policy, Object original) {
        if (!(original instanceof String) || policy.storageKey.length != 32) return original;
        String value = (String) original;
        if (value.isEmpty() || "external_primary".equals(value)
            || "internal".equals(value) || "external".equals(value)
            || "unknown".equals(value)) {
            return value;
        }
        try {
            return Ids.volumeUuid(policy.storageKey, value.toUpperCase(java.util.Locale.ROOT))
                .toLowerCase(java.util.Locale.ROOT);
        } catch (Throwable ignored) {
            return value;
        }
    }

    private static String manufacturerCode(String meid) {
        return meid != null && meid.length() >= 8 ? meid.substring(0, 8) : "";
    }

    private static Object handleMediaGeneration(IdentityHooks policy, Object[] args,
                                                Object original) {
        if (!(original instanceof Long)) return original;
        long value = (Long) original;
        if (value < 0) return value;
        try {
            String volume = args.length > 1 && args[1] instanceof String ? (String) args[1] : "";
            if (volume.isEmpty()) {
                return policy.mediaStoreGeneration > 0 ? policy.mediaStoreGeneration : value;
            }
            return policy.storageKey.length == 32 ? Ids.positiveLong(policy.storageKey, volume)
                : value;
        } catch (Throwable ignored) {
            return value;
        }
    }

    private static Object handleMediaVersion(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof String) || policy.mediaStoreKey.length != 32) return original;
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

    private static int slot(IdentityHooks.Hook hook, Object[] args) {
        if (hook.isStatic || args.length < 2 || !(args[args.length - 1] instanceof Integer)) {
            return 0;
        }
        return (Integer) args[args.length - 1];
    }

    /** Resolves slot index for a TelephonyManager bound via createForSubscriptionId. */
    private static int tmSlot(Object[] args) {
        if (Build.VERSION.SDK_INT < 30 || args.length == 0
            || !(args[0] instanceof TelephonyManager)) {
            return 0;
        }
        try {
            int subId = ((TelephonyManager) args[0]).getSubscriptionId();
            if (subId != SubscriptionManager.DEFAULT_SUBSCRIPTION_ID
                && subId != SubscriptionManager.INVALID_SUBSCRIPTION_ID) {
                int mapped = SubscriptionManager.getSlotIndex(subId);
                if (mapped >= 0) return mapped;
            }
        } catch (Throwable ignored) {
            // Fall back to primary slot.
        }
        return 0;
    }

    /** Maps a subscription id to its physical slot index via SubscriptionManager. */
    private static int subSlot(IdentityHooks.Hook hook, Object[] args) {
        int subId = slot(hook, args);
        if (Build.VERSION.SDK_INT >= 29 && subId >= 0) {
            try {
                int mapped = SubscriptionManager.getSlotIndex(subId);
                if (mapped >= 0) return mapped;
            } catch (Throwable ignored) {
                // Fall back to deterministic mapping.
            }
        }
        return subId > 1 ? (subId - 1) & 1 : 0;
    }

    private static int objectSlot(Object[] args) {
        if (args.length == 0 || args[0] == null) return 0;
        try {
            if (args[0] instanceof SubscriptionInfo) {
                return ((SubscriptionInfo) args[0]).getSimSlotIndex();
            } else if (args[0] instanceof UiccCardInfo) {
                return ((UiccCardInfo) args[0]).getPhysicalSlotIndex();
            } else if (args[0] instanceof UiccPortInfo) {
                return ((UiccPortInfo) args[0]).getLogicalSlotIndex();
            }
        } catch (Throwable ignored) {
            return 0;
        }
        return 0;
    }

    private static Object replaceNonPlaceholder(Object original, String replacement) {
        if (!(original instanceof String)) return original;
        String value = (String) original;
        if (Ids.isPlaceholder(value) || replacement == null || replacement.isEmpty()) return value;
        return replacement;
    }

    private static Object replaceNonPlaceholderMac(Object original, String replacement) {
        if (!(original instanceof String)) return original;
        String value = (String) original;
        if (Ids.isPlaceholderMac(value) || replacement == null || replacement.isEmpty()) {
            return value;
        }
        return replacement;
    }

    private static Object replaceNonZeroUuid(Object original, String replacement) {
        if (!(original instanceof String)) return original;
        String value = (String) original;
        if (value.isEmpty() || "unknown".equals(value) || Ids.isZeroId(value)
            || replacement == null || replacement.isEmpty()) {
            return value;
        }
        return replacement;
    }

    private static String safe(String value) {
        return value == null ? "" : value;
    }
}
