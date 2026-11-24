// SPDX-License-Identifier: GPL-3.0-only
#include "language.hpp"
#include "art_hooks.hpp"

#include <android/log.h>
#include <vector>

namespace duck::language {
void install_properties(const std::string &locale);

bool install(JNIEnv *env, const std::string &locale, std::vector<char> &dex) {
    if (env->PushLocalFrame(32) < 0) {
        env->ExceptionClear();
        return false;
    }
    // The shared ART backend owns the single LSPlant/ShadowHook instance used
    // by every embedded component in this process.
    duck::art::Availability availability = duck::art::ensure(env);
    bool resident = availability != duck::art::Availability::unavailable;
    if (availability == duck::art::Availability::ready) {
        install_properties(locale);
        jclass entry = duck::art::load(
            env, dex.data(), dex.size(), "dev.duck.toolbox.language.LanguageHooks");
        if (entry && !env->ExceptionCheck()) {
            JNINativeMethod methods[] = {
                {const_cast<char *>("hook"),
                 const_cast<char *>(
                     "(Ljava/lang/reflect/Method;Ljava/lang/Object;Ljava/lang/reflect/Method;)"
                     "Ljava/lang/reflect/Method;"),
                 reinterpret_cast<void *>(duck::art::hook)},
                {const_cast<char *>("deoptimize"),
                 const_cast<char *>("(Ljava/lang/reflect/Method;)Z"),
                 reinterpret_cast<void *>(duck::art::deoptimize)}};
            if (env->RegisterNatives(entry, methods, 2) == JNI_OK) {
                auto install = env->GetStaticMethodID(entry, "install", "(Ljava/lang/String;)I");
                if (install && !env->ExceptionCheck()) {
                    auto tag = env->NewStringUTF(locale.c_str());
                    if (tag && !env->ExceptionCheck()) {
                        jint count = env->CallStaticIntMethod(entry, install, tag);
                        if (!env->ExceptionCheck()) {
                            __android_log_print(ANDROID_LOG_INFO, "DuckLanguage",
                                                "Installed %d language hooks", count);
                        }
                    }
                }
            }
        }
    }
    if (env->ExceptionCheck()) {
        __android_log_print(ANDROID_LOG_WARN, "DuckLanguage",
                            "Language hook initialization failed");
        env->ExceptionClear();
    }
    env->PopLocalFrame(nullptr);
    return resident;
}
}
