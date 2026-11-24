// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <jni.h>

// Installs the process-local Vulkan result filters using the shared
// ShadowHook instance owned by the ART hook backend.
extern "C" JNIEXPORT jboolean JNICALL
Java_dev_duck_toolbox_identity_IdentityHooks_installVulkan(
    JNIEnv *env, jclass, jbyteArray device, jbyteArray driver, jbyteArray pipeline);
