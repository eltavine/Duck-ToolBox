// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import android.database.CharArrayBuffer;
import android.database.Cursor;
import android.database.CursorWrapper;
import android.net.Uri;
import android.os.Bundle;

/**
 * Direct ContentResolver interception for AOSP SettingsProvider (`GET_secure`,
 * `GET_global`, `content://settings/{secure,global}`) and Google Services
 * Framework (`content://com.google.android.gsf.gservices` `android_id`).
 *
 * <p>Preserves null results, empty cursors and security exceptions so hooks
 * never invent permissions or values that the platform denied.
 */
final class IdentityContent {
    private static final String SETTINGS_AUTHORITY = "settings";
    private static final String GSF_AUTHORITY = "com.google.android.gsf.gservices";
    private static final String CALL_GET_SECURE = "GET_secure";
    private static final String CALL_GET_GLOBAL = "GET_global";
    private static final String VALUE_KEY = "value";
    private static final String ARG_SELECTION = "android:query-arg-sql-selection";
    private static final String ARG_SELECTION_ARGS = "android:query-arg-sql-selection-args";

    private IdentityContent() {}

    static Object filterCall(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof Bundle) || args.length < 4) return original;
        String authority = extractAuthority(args[1]);
        if (!SETTINGS_AUTHORITY.equals(authority)) return original;
        if (!(args[2] instanceof String) || !(args[3] instanceof String)) return original;
        String method = (String) args[2];
        String name = (String) args[3];
        Bundle bundle = (Bundle) original;
        if (!bundle.containsKey(VALUE_KEY)) return original;
        String current = bundle.getString(VALUE_KEY);
        if (current == null) return original;
        String replacement = null;
        if (CALL_GET_SECURE.equals(method)) {
            replacement = policy.replaceSecureSetting(name, current);
        } else if (CALL_GET_GLOBAL.equals(method)) {
            replacement = policy.replaceGlobalSetting(name, current);
        }
        if (replacement == null || replacement.equals(current)) return original;
        Bundle copy = new Bundle(bundle);
        copy.putString(VALUE_KEY, replacement);
        return copy;
    }

    /**
     * Filters direct `ContentProviderClient.call` (both 3-arg and API 29+ 4-arg
     * overloads) so callers that acquire a client for `"settings"` directly
     * receive the same values as `Settings.Secure` / `Settings.Global`.
     */
    static Object filterClientCall(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof Bundle)) return original;
        String authority;
        String method;
        String name;
        if (args.length >= 5 && args[1] instanceof String && args[2] instanceof String
            && args[3] instanceof String) {
            authority = (String) args[1];
            method = (String) args[2];
            name = (String) args[3];
        } else if (args.length >= 4 && args[1] instanceof String && args[2] instanceof String) {
            authority = SETTINGS_AUTHORITY;
            method = (String) args[1];
            name = (String) args[2];
        } else {
            return original;
        }
        if (!SETTINGS_AUTHORITY.equals(authority)) return original;
        if (!CALL_GET_SECURE.equals(method) && !CALL_GET_GLOBAL.equals(method)) return original;
        Bundle bundle = (Bundle) original;
        if (!bundle.containsKey(VALUE_KEY)) return original;
        String current = bundle.getString(VALUE_KEY);
        if (current == null) return original;
        String replacement = CALL_GET_SECURE.equals(method)
            ? policy.replaceSecureSetting(name, current)
            : policy.replaceGlobalSetting(name, current);
        if (replacement == null || replacement.equals(current)) return original;
        Bundle copy = new Bundle(bundle);
        copy.putString(VALUE_KEY, replacement);
        return copy;
    }

    static Object filterQuery(IdentityHooks policy, Object[] args, Object original) {
        if (!(original instanceof Cursor) || args.length < 2 || !(args[1] instanceof Uri)) {
            return original;
        }
        Uri uri = (Uri) args[1];
        String authority = uri.getAuthority();
        if (GSF_AUTHORITY.equals(authority)) {
            if (policy.gsfId.isEmpty()) return original;
            return new GsfCursor((Cursor) original, policy.gsfId);
        }
        if (SETTINGS_AUTHORITY.equals(authority)) {
            String path = uri.getPath();
            if (path == null) return original;
            boolean secure = path.equals("/secure") || path.startsWith("/secure/");
            boolean global = !secure && (path.equals("/global") || path.startsWith("/global/"));
            if (!secure && !global) return original;
            String fixedName = null;
            int prefixLen = secure ? "/secure/".length() : "/global/".length();
            if (path.length() > prefixLen) {
                fixedName = path.substring(prefixLen);
                while (fixedName.endsWith("/")) {
                    fixedName = fixedName.substring(0, fixedName.length() - 1);
                }
                if (fixedName.isEmpty()) fixedName = null;
            } else if (args.length > 3 && args[3] instanceof Bundle) {
                fixedName = extractQueriedSettingName((Bundle) args[3]);
            }
            return new SettingsCursor((Cursor) original, policy, secure, fixedName);
        }
        return original;
    }

    private static String extractQueriedSettingName(Bundle queryArgs) {
        try {
            String[] selectionArgs = queryArgs.getStringArray(ARG_SELECTION_ARGS);
            if (selectionArgs != null && selectionArgs.length == 1
                && selectionArgs[0] != null && !selectionArgs[0].isEmpty()) {
                return selectionArgs[0];
            }
            String selection = queryArgs.getString(ARG_SELECTION);
            if (selection != null) {
                for (String key : new String[] {
                    "android_id", "bluetooth_address_2", "bluetooth_address",
                    "bluetooth_name", "device_name", "boot_count"
                }) {
                    if (selection.contains("'" + key + "'") || selection.contains("\"" + key + "\"")) {
                        return key;
                    }
                }
            }
        } catch (Throwable ignored) {
            // Malformed query bundle; rely on cursor's name column if present.
        }
        return null;
    }

    private static String extractAuthority(Object target) {
        if (target instanceof Uri) return ((Uri) target).getAuthority();
        if (target instanceof String) return (String) target;
        return null;
    }

    /**
     * Wraps a GSF gservices cursor (`key` in col 0, `value` in col 1) and
     * replaces only the `android_id` row with the derived 64-bit decimal GSF ID.
     */
    private static final class GsfCursor extends CursorWrapper {
        private final String gsfId;

        GsfCursor(Cursor cursor, String gsfId) {
            super(cursor);
            this.gsfId = gsfId;
        }

        private boolean isAndroidIdRow() {
            try {
                return getColumnCount() >= 2 && "android_id".equals(super.getString(0));
            } catch (Throwable ignored) {
                return false;
            }
        }

        @Override
        public String getString(int columnIndex) {
            String original = super.getString(columnIndex);
            if (columnIndex == 1 && !Ids.isPlaceholder(original) && isAndroidIdRow()) {
                return gsfId;
            }
            return original;
        }

        @Override
        public long getLong(int columnIndex) {
            long original = super.getLong(columnIndex);
            if (columnIndex == 1 && original > 0 && isAndroidIdRow()) {
                try {
                    return Long.parseLong(gsfId);
                } catch (NumberFormatException ignored) {
                    return original;
                }
            }
            return original;
        }

        @Override
        public void copyStringToBuffer(int columnIndex, CharArrayBuffer buffer) {
            if (columnIndex == 1 && buffer != null && isAndroidIdRow()) {
                String value = getString(columnIndex);
                if (value != null) {
                    writeBuffer(value, buffer);
                    return;
                }
            }
            super.copyStringToBuffer(columnIndex, buffer);
        }
    }

    /**
     * Wraps a `content://settings/{secure,global}` cursor so direct provider
     * queries return the same values as `Settings.Secure` / `Settings.Global`.
     */
    private static final class SettingsCursor extends CursorWrapper {
        private final IdentityHooks policy;
        private final boolean secure;
        private final String fixedName;
        private final int nameColumn;
        private final int valueColumn;

        SettingsCursor(Cursor cursor, IdentityHooks policy, boolean secure, String fixedName) {
            super(cursor);
            this.policy = policy;
            this.secure = secure;
            this.fixedName = fixedName;
            this.nameColumn = cursor.getColumnIndex("name");
            this.valueColumn = cursor.getColumnIndex("value");
        }

        private boolean isValueColumn(int columnIndex) {
            return valueColumn >= 0 ? columnIndex == valueColumn : columnIndex == 0;
        }

        private String resolveKey() {
            if (fixedName != null) return fixedName;
            if (nameColumn < 0) return null;
            try {
                return super.getString(nameColumn);
            } catch (Throwable ignored) {
                return null;
            }
        }

        @Override
        public String getString(int columnIndex) {
            String original = super.getString(columnIndex);
            if (original == null || !isValueColumn(columnIndex)) return original;
            String key = resolveKey();
            if (key == null) return original;
            String replacement = secure
                ? policy.replaceSecureSetting(key, original)
                : policy.replaceGlobalSetting(key, original);
            return replacement != null ? replacement : original;
        }

        @Override
        public int getInt(int columnIndex) {
            int original = super.getInt(columnIndex);
            if (secure || policy.bootCount <= 0 || original <= 0 || !isValueColumn(columnIndex)) {
                return original;
            }
            return "boot_count".equals(resolveKey()) ? policy.bootCount : original;
        }

        @Override
        public long getLong(int columnIndex) {
            long original = super.getLong(columnIndex);
            if (secure || policy.bootCount <= 0 || original <= 0 || !isValueColumn(columnIndex)) {
                return original;
            }
            return "boot_count".equals(resolveKey()) ? policy.bootCount : original;
        }

        @Override
        public void copyStringToBuffer(int columnIndex, CharArrayBuffer buffer) {
            if (buffer != null && isValueColumn(columnIndex)) {
                String value = getString(columnIndex);
                if (value != null) {
                    writeBuffer(value, buffer);
                    return;
                }
            }
            super.copyStringToBuffer(columnIndex, buffer);
        }
    }

    private static void writeBuffer(String value, CharArrayBuffer buffer) {
        int len = value.length();
        if (buffer.data == null || buffer.data.length < len) {
            buffer.data = value.toCharArray();
        } else {
            value.getChars(0, len, buffer.data, 0);
        }
        buffer.sizeCopied = len;
    }
}
