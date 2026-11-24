// SPDX-License-Identifier: GPL-3.0-only
#include "identity.hpp"
#include "art_hooks.hpp"
#include "vulkan.hpp"

#include <android/log.h>
#include <mutex>
#include <vector>

namespace {
constexpr size_t kMaxPlan = 64 * 1024;
constexpr size_t kMaxDex = 1024 * 1024;

struct LocalFrame {
    JNIEnv *env;
    bool pushed;
    explicit LocalFrame(JNIEnv *environment)
        : env(environment), pushed(environment->PushLocalFrame(64) == 0) {}
    ~LocalFrame() {
        if (pushed) env->PopLocalFrame(nullptr);
    }
};

std::mutex install_lock;
bool attempted = false;
bool installed = false;
// InMemoryDexClassLoader keeps a reference to this buffer for the process
// lifetime, so the bytes must never be released after install().
std::vector<unsigned char> dex_storage;
}

extern "C" int duck_identity_install(JNIEnv *env, const char *plan, size_t plan_len,
                                     const unsigned char *dex, size_t dex_len) {
    (void)plan_len;
    if (!env || !plan || plan_len == 0 || plan_len > kMaxPlan || !dex || dex_len == 0
        || dex_len > kMaxDex) {
        return 0;
    }
    std::lock_guard guard(install_lock);
    if (attempted) return installed ? 2 : 1;
    attempted = true;

    duck::art::Availability availability = duck::art::ensure(env);
    if (availability == duck::art::Availability::unavailable) return 0;

    LocalFrame frame(env);
    if (!frame.pushed) {
        env->ExceptionClear();
        return 1;
    }
    dex_storage.assign(dex, dex + dex_len);
    jclass hooks = duck::art::load(env, dex_storage.data(), dex_storage.size(),
                                   "dev.duck.toolbox.identity.IdentityHooks");
    if (!hooks || env->ExceptionCheck()) {
        if (env->ExceptionCheck()) env->ExceptionClear();
        __android_log_print(ANDROID_LOG_WARN, "DuckIdentity", "identity class unavailable");
        return 1;
    }
    JNINativeMethod methods[] = {
        {const_cast<char *>("hook"),
         const_cast<char *>(
             "(Ljava/lang/reflect/Method;Ljava/lang/Object;Ljava/lang/reflect/Method;)"
             "Ljava/lang/reflect/Method;"),
         reinterpret_cast<void *>(duck::art::hook)},
        {const_cast<char *>("installVulkan"), const_cast<char *>("([B[B[B)Z"),
         reinterpret_cast<void *>(
             Java_dev_duck_toolbox_identity_IdentityHooks_installVulkan)}};
    if (env->RegisterNatives(hooks, methods, 2) != JNI_OK) {
        env->ExceptionClear();
        return 1;
    }
    jmethodID install = env->GetStaticMethodID(hooks, "install", "(Ljava/lang/String;)I");
    if (!install || env->ExceptionCheck()) {
        if (env->ExceptionCheck()) env->ExceptionClear();
        return 1;
    }
    jstring plan_text = env->NewStringUTF(plan);
    if (!plan_text || env->ExceptionCheck()) {
        if (env->ExceptionCheck()) env->ExceptionClear();
        return 1;
    }
    jint count = env->CallStaticIntMethod(hooks, install, plan_text);
    if (env->ExceptionCheck()) {
        env->ExceptionClear();
        return 1;
    }
    installed = count >= 0;
    if (!installed) {
        __android_log_print(ANDROID_LOG_WARN, "DuckIdentity", "identity hooks rejected");
    }
    return installed ? 2 : 1;
}
