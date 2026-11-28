// SPDX-License-Identifier: GPL-3.0-only
#include "art_hooks.hpp"
#include "pthread_keys.hpp"

#include "lsplant.hpp"
#include "shadowhook.h"
#include "xdl.h"

#include <android/log.h>
#include <atomic>
#include <map>
#include <mutex>
#include <vector>

extern "C" void *duck_xdl_dsym_prefix(void *handle, const char *prefix);

namespace duck::art {
namespace {
std::atomic<Availability> state{Availability::unavailable};
std::mutex initialization;
std::mutex trampoline_lock;
std::map<void *, void *> trampolines;

void *inline_hook(void *target, void *replacement) {
    void *original = nullptr;
    void *stub = shadowhook_hook_sym_addr(target, replacement, &original);
    if (!stub) return nullptr;
    std::lock_guard lock(trampoline_lock);
    trampolines[target] = stub;
    return original;
}

bool inline_unhook(void *target) {
    std::lock_guard lock(trampoline_lock);
    auto found = trampolines.find(target);
    if (found == trampolines.end()) return false;
    bool result = shadowhook_unhook(found->second) == 0;
    if (result) trampolines.erase(found);
    return result;
}
}

Availability ensure(JNIEnv *env) {
    Availability current = state.load(std::memory_order_acquire);
    if (current != Availability::unavailable) return current;
    if (!env) return Availability::unavailable;
    std::lock_guard guard(initialization);
    current = state.load(std::memory_order_acquire);
    if (current != Availability::unavailable) return current;

    void *art = xdl_open("libart.so", XDL_DEFAULT);
    if (!art) return Availability::unavailable;
    struct Symbols {
        void *handle;
        ~Symbols() { xdl_close(handle); }
    } symbols{art};

    // ShadowHook installs process-wide signal handlers during initialization.
    // From this point the shared object must stay resident even if the rest of
    // the setup fails, otherwise the handlers would point at unmapped code.
    duck::keep_pthread_keys();
    state.store(Availability::resident, std::memory_order_release);
    if (shadowhook_init(SHADOWHOOK_MODE_UNIQUE, false) != 0) {
        __android_log_print(ANDROID_LOG_WARN, "DuckHook", "inline hook backend unavailable");
        return Availability::resident;
    }

    lsplant::InitInfo info{
        .inline_hooker = inline_hook,
        .inline_unhooker = inline_unhook,
        .art_symbol_resolver = [art](std::string_view symbol) {
            std::string name(symbol);
            void *address = xdl_sym(art, name.c_str(), nullptr);
            return address ? address : xdl_dsym(art, name.c_str(), nullptr);
        },
        .art_symbol_prefix_resolver = [art](std::string_view prefix) {
            std::string name(prefix);
            return duck_xdl_dsym_prefix(art, name.c_str());
        },
        .generated_class_name = "RuntimeProxy_",
        .generated_source_name = "",
        .generated_field_name = "delegate",
    };
    bool initialized = lsplant::Init(env, info);
    // The pinned LSPlant resolves symbols during InitNative; cached addresses
    // point into ART itself, so xDL's lookup metadata is released on return.
    if (!initialized || env->ExceptionCheck()) {
        if (env->ExceptionCheck()) env->ExceptionClear();
        __android_log_print(ANDROID_LOG_WARN, "DuckHook", "ART hook backend unavailable");
        return Availability::resident;
    }
    state.store(Availability::ready, std::memory_order_release);
    return Availability::ready;
}

jobject hook(JNIEnv *env, jclass, jobject method, jobject owner, jobject callback) {
    return lsplant::Hook(env, method, owner, callback);
}

jboolean deoptimize(JNIEnv *env, jclass, jobject method) {
    return lsplant::Deoptimize(env, method);
}

jclass load(JNIEnv *env, const void *dex, size_t size, const char *name) {
    if (!env || !dex || size == 0 || !name) return nullptr;
    jclass loaders = env->FindClass("java/lang/ClassLoader");
    if (!loaders || env->ExceptionCheck()) return nullptr;
    jmethodID system = env->GetStaticMethodID(
        loaders, "getSystemClassLoader", "()Ljava/lang/ClassLoader;");
    if (!system || env->ExceptionCheck()) return nullptr;
    jobject parent = env->CallStaticObjectMethod(loaders, system);
    if (!parent || env->ExceptionCheck()) return nullptr;
    jclass clazz = env->FindClass("dalvik/system/InMemoryDexClassLoader");
    if (!clazz || env->ExceptionCheck()) return nullptr;
    jmethodID constructor = env->GetMethodID(
        clazz, "<init>", "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V");
    if (!constructor || env->ExceptionCheck()) return nullptr;
    jobject buffer = env->NewDirectByteBuffer(
        const_cast<void *>(dex), static_cast<jlong>(size));
    if (!buffer || env->ExceptionCheck()) return nullptr;
    jobject loader = env->NewObject(clazz, constructor, buffer, parent);
    if (!loader || env->ExceptionCheck()) return nullptr;
    jmethodID load_class = env->GetMethodID(
        loaders, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;");
    if (!load_class || env->ExceptionCheck()) return nullptr;
    jstring class_name = env->NewStringUTF(name);
    if (!class_name || env->ExceptionCheck()) return nullptr;
    auto result = static_cast<jclass>(env->CallObjectMethod(loader, load_class, class_name));
    if (env->ExceptionCheck()) return nullptr;
    return result;
}
}
