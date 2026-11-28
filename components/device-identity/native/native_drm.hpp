// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <jni.h>

// Installs the process-local NDK AMediaDrm_getPropertyByteArray filter using
// the shared lazy library watcher so Java MediaDrm and native AMediaDrm return
// the exact same derived deviceUniqueId.
extern "C" JNIEXPORT jboolean JNICALL
Java_dev_duck_toolbox_identity_IdentityHooks_installNativeDrm(JNIEnv *env, jclass,
                                                              jbyteArray device_unique_id);
