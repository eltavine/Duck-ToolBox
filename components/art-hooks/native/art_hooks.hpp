// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <jni.h>
#include <cstddef>

namespace duck::art {
/// One process-local ART backend shared by every embedded component.
///
/// `resident` means process-wide hooking state (signal handlers or ART
/// patches) exists and the shared library must stay loaded, even though no
/// hook from this component was installed. `ready` additionally means the
/// LSPlant/ShadowHook pair accepts new hooks.
enum class Availability { unavailable = 0, resident = 1, ready = 2 };

Availability ensure(JNIEnv *env);

jobject hook(JNIEnv *env, jclass, jobject method, jobject owner, jobject callback);
jboolean deoptimize(JNIEnv *env, jclass, jobject method);

/// Loads `name` from an in-memory DEX whose bytes must outlive the class.
jclass load(JNIEnv *env, const void *dex, size_t size, const char *name);
}
