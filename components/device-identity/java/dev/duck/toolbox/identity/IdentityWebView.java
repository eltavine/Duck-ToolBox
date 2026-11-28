// SPDX-License-Identifier: GPL-3.0-only
package dev.duck.toolbox.identity;

import android.content.Context;
import android.webkit.WebSettings;
import android.webkit.WebView;

import java.lang.reflect.Method;
import java.util.Arrays;
import java.util.List;

/**
 * WebView User-Agent and AndroidX WebKit UserAgentMetadata coordination.
 *
 * <p>Preserves the real host Chromium version (unless explicitly overridden)
 * and any app-appended custom UA suffix so User-Agent, Sec-CH-UA* client hints
 * and Blink/V8 engine behavior stay consistent without breaking hybrid apps.
 */
final class IdentityWebView {
    private final IdentityHooks owner;
    private final String fallbackUserAgent;
    private final String model;
    private final String androidVersion;
    private final String buildId;
    private final String platformVersion;
    private final String configuredFullVersion;
    private final boolean preserveChromeVersion;

    private volatile String detectedChromeVersion;
    private volatile boolean metadataHooked;
    private volatile Object cachedMetadata;
    private volatile String cachedMetadataVersion;
    private volatile ClassLoader metadataLoader;
    private volatile Method setMetadataMethod;

    IdentityWebView(IdentityHooks owner, String fallbackUserAgent, String model,
                    String platformVersion, String configuredFullVersion,
                    boolean preserveChromeVersion) {
        this.owner = owner;
        this.fallbackUserAgent = fallbackUserAgent == null ? "" : fallbackUserAgent;
        this.model = model == null ? "" : model;
        this.platformVersion = platformVersion == null ? "" : platformVersion;
        this.configuredFullVersion = configuredFullVersion == null ? "" : configuredFullVersion;
        this.preserveChromeVersion = preserveChromeVersion;
        this.androidVersion = extractAndroidVersion(this.fallbackUserAgent, this.platformVersion);
        this.buildId = extractBuildId(this.fallbackUserAgent);
    }

    boolean enabled() {
        return !fallbackUserAgent.isEmpty();
    }

    boolean metadataInstalled() {
        return !enabled() || metadataHooked;
    }

    /**
     * Aligns the process-local JVM `http.agent` property (initialized in Zygote
     * prior to Build field spoofing) with the profile's Android version, model
     * and build id without touching any persistent or cross-process state.
     */
    void applyDalvikUserAgent() {
        if (!enabled()) return;
        try {
            String current = System.getProperty("http.agent");
            String updated = Ids.rewriteDalvikAgent(current, androidVersion, model, buildId);
            if (updated != null && !updated.isEmpty() && !updated.equals(current)) {
                System.setProperty("http.agent", updated);
            }
        } catch (Throwable ignored) {
            // Best-effort JVM property alignment.
        }
    }

    void installMetadata(ClassLoader loader) {
        if (!enabled() || loader == null || metadataHooked) return;
        synchronized (this) {
            if (metadataHooked) return;
            try {
                Class<?> compat = Class.forName("androidx.webkit.WebSettingsCompat", false, loader);
                Class<?> metadataClass =
                    Class.forName("androidx.webkit.UserAgentMetadata", false, loader);
                String full = effectiveChromeVersion();
                Object metadata = buildMetadata(loader, full);
                if (metadata == null) return;
                Method set = compat.getMethod(
                    "setUserAgentMetadata", WebSettings.class, metadataClass);
                Method get = compat.getMethod("getUserAgentMetadata", WebSettings.class);
                metadataLoader = loader;
                cachedMetadataVersion = full;
                cachedMetadata = metadata;
                setMetadataMethod = set;
                owner.installHook(set, IdentityHooks.Kind.WEBVIEW_METADATA_SET);
                owner.installHook(get, IdentityHooks.Kind.WEBVIEW_METADATA_GET);
                metadataHooked = true;
            } catch (ClassNotFoundException | NoSuchMethodException | LinkageError
                     | RuntimeException ignored) {
                // AndroidX WebKit may not be loaded yet or may not be bundled.
            }
        }
    }

    String rewriteDefaultUserAgent(String original) {
        if (!enabled() || original == null || original.isEmpty()) return original;
        observeHostChromeVersion(original);
        return Ids.rewriteUserAgent(
            original, fallbackUserAgent, androidVersion, model, buildId, preserveChromeVersion);
    }

    void configureSettings(WebSettings settings) {
        if (!enabled() || settings == null) return;
        try {
            String current = settings.getUserAgentString();
            observeHostChromeVersion(current);
            String rewritten = Ids.rewriteUserAgent(
                current, fallbackUserAgent, androidVersion, model, buildId, preserveChromeVersion);
            if (rewritten != null && !rewritten.isEmpty() && !rewritten.equals(current)) {
                settings.setUserAgentString(rewritten);
            }
            applyMetadata(settings);
        } catch (Throwable ignored) {
            // Some WebView providers reject mutation prior to full initialization.
        }
    }

    void prepareLoad(WebView view) {
        if (!enabled() || view == null) return;
        try {
            // `WebView.getSettings()` is already hooked by WEBVIEW_SETTINGS and
            // runs `configureSettings` once, avoiding duplicate work per load.
            view.getSettings();
        } catch (Throwable ignored) {
            // A WebView without accessible settings still proceeds normally.
        }
    }

    Object currentMetadata() {
        ClassLoader loader = metadataLoader;
        String version = effectiveChromeVersion();
        if (loader != null && !version.equals(cachedMetadataVersion)) {
            Object rebuilt = buildMetadata(loader, version);
            if (rebuilt != null) {
                cachedMetadataVersion = version;
                cachedMetadata = rebuilt;
            }
        }
        return cachedMetadata;
    }

    private void applyMetadata(WebSettings settings) {
        if (settings == null) return;
        if (!metadataHooked) {
            Context app = IdentityHooks.application();
            if (app != null) {
                try {
                    installMetadata(app.getClassLoader());
                } catch (Throwable ignored) {
                    // Wait until Context is attached.
                }
            }
        }
        Method set = setMetadataMethod;
        Object metadata = currentMetadata();
        if (set == null || metadata == null) return;
        try {
            set.invoke(null, settings, metadata);
        } catch (Throwable ignored) {
            // Provider may not expose the USER_AGENT_METADATA feature.
        }
    }

    private void observeHostChromeVersion(String ua) {
        if (!preserveChromeVersion || detectedChromeVersion != null) return;
        String version = Ids.extractChromeVersion(ua);
        if (version != null && !version.isEmpty()) {
            detectedChromeVersion = version;
        }
    }

    private String effectiveChromeVersion() {
        if (preserveChromeVersion && detectedChromeVersion != null) {
            return detectedChromeVersion;
        }
        return configuredFullVersion.isEmpty() ? "140.0.7339.207" : configuredFullVersion;
    }

    private Object buildMetadata(ClassLoader loader, String full) {
        try {
            String major = full.split("\\.")[0];
            Class<?> brandBuilder = Class.forName(
                "androidx.webkit.UserAgentMetadata$BrandVersion$Builder", false, loader);
            // Match Chromium Android WebView's real Sec-CH-UA brand list
            // (`components/embedder_support/user_agent_utils.cc`).
            Object webviewBrand = brand(brandBuilder, "Android WebView", major, full);
            Object chromium = brand(brandBuilder, "Chromium", major, full);
            Object grease = brand(brandBuilder, "Not_A Brand", "99", "99.0.0.0");
            Class<?> builderClass =
                Class.forName("androidx.webkit.UserAgentMetadata$Builder", false, loader);
            Object builder = builderClass.getConstructor().newInstance();
            builderClass.getMethod("setBrandVersionList", List.class)
                .invoke(builder, Arrays.asList(webviewBrand, chromium, grease));
            builderClass.getMethod("setFullVersion", String.class).invoke(builder, full);
            builderClass.getMethod("setPlatform", String.class).invoke(builder, "Android");
            builderClass.getMethod("setPlatformVersion", String.class).invoke(builder,
                platformVersion.isEmpty() ? "17.0.0" : platformVersion);
            builderClass.getMethod("setArchitecture", String.class).invoke(builder, "");
            builderClass.getMethod("setModel", String.class).invoke(builder,
                model.isEmpty() ? "Pixel 7" : model);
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

    private static String extractAndroidVersion(String ua, String platformVersion) {
        int start = ua.indexOf("Android ");
        if (start >= 0) {
            int from = start + "Android ".length();
            int end = ua.indexOf(';', from);
            if (end > from) return ua.substring(from, end).trim();
        }
        if (platformVersion != null && !platformVersion.isEmpty()) {
            int dot = platformVersion.indexOf('.');
            return dot > 0 ? platformVersion.substring(0, dot) : platformVersion;
        }
        return "17";
    }

    private static String extractBuildId(String ua) {
        int start = ua.indexOf("Build/");
        if (start < 0) return "";
        int from = start + "Build/".length();
        int end = from;
        while (end < ua.length()) {
            char ch = ua.charAt(end);
            if (ch == ';' || ch == ')') break;
            end++;
        }
        return end > from ? ua.substring(from, end).trim() : "";
    }
}
