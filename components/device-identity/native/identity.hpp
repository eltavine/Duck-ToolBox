// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <jni.h>
#include <cstddef>

/// Installs the process-local identity hooks.
///
/// Return value: 0 = no global hooking state exists (the caller may unload),
/// 1 = hooking state is resident but installation failed, 2 = hooks installed.
extern "C" int duck_identity_install(JNIEnv *env, const char *plan, size_t plan_len,
                                     const unsigned char *dex, size_t dex_len);
