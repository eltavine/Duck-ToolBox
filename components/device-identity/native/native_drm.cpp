// SPDX-License-Identifier: GPL-3.0-only
#include "native_drm.hpp"
#include "native_loader.hpp"

#include <dlfcn.h>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <mutex>

#include "shadowhook.h"

namespace {
constexpr size_t kDrmIdSize = 32;
constexpr size_t kPaddedSize = 64;
constexpr int32_t kMediaOk = 0;

// Matches the stable Android NDK C ABI in <media/NdkMediaDrm.h> (API 21+)
// without adding a DT_NEEDED dependency on libmediandk.so.
struct AMediaDrm;
struct AMediaDrmByteArray {
    const uint8_t *ptr;
    size_t length;
};

using GetPropertyByteArrayFn = int32_t (*)(AMediaDrm *, const char *, AMediaDrmByteArray *);

std::mutex lock;
std::mutex symbols_lock;
bool installed = false;
std::atomic<bool> hooked{false};
alignas(16) uint8_t derived_id[kPaddedSize] = {};
GetPropertyByteArrayFn original_get_property = nullptr;

bool all_zero(const uint8_t *data, size_t length) {
    for (size_t index = 0; index < length; ++index) {
        if (data[index] != 0) return false;
    }
    return true;
}

int32_t hooked_get_property(AMediaDrm *drm, const char *property_name,
                            AMediaDrmByteArray *property_value) {
    int32_t status =
        original_get_property ? original_get_property(drm, property_name, property_value) : -10000;
    if (status != kMediaOk || !property_name || !property_value || !property_value->ptr
        || property_value->length == 0) {
        return status;
    }
    if (std::strcmp(property_name, "deviceUniqueId") != 0) return status;
    if (all_zero(property_value->ptr, property_value->length)) return status;
    if (property_value->length <= kPaddedSize) {
        // Per NdkMediaDrm.h, `propertyValue->ptr` is borrowed and must not be
        // freed by the caller; pointing to our immutable derived buffer keeps
        // the original length while guaranteeing Java/NDK parity.
        property_value->ptr = derived_id;
    }
    return status;
}

void install_symbols(void *handle) {
    if (!handle || hooked.load(std::memory_order_acquire)) return;
    std::lock_guard guard(symbols_lock);
    if (hooked.load(std::memory_order_relaxed)) return;
    void *symbol = dlsym(handle, "AMediaDrm_getPropertyByteArray");
    if (!symbol) return;
    if (shadowhook_hook_sym_addr(symbol, reinterpret_cast<void *>(hooked_get_property),
                                 reinterpret_cast<void **>(&original_get_property))) {
        hooked.store(true, std::memory_order_release);
    }
}
}  // namespace

extern "C" JNIEXPORT jboolean JNICALL
Java_dev_duck_toolbox_identity_IdentityHooks_installNativeDrm(JNIEnv *env, jclass,
                                                              jbyteArray device_unique_id) {
    if (!env || !device_unique_id || env->GetArrayLength(device_unique_id) != kDrmIdSize) {
        return JNI_FALSE;
    }
    std::lock_guard guard(lock);
    if (installed) return JNI_TRUE;
    std::memset(derived_id, 0, sizeof(derived_id));
    env->GetByteArrayRegion(device_unique_id, 0, kDrmIdSize,
                            reinterpret_cast<jbyte *>(derived_id));
    if (env->ExceptionCheck()) {
        env->ExceptionClear();
        return JNI_FALSE;
    }
    if (all_zero(derived_id, kDrmIdSize)) return JNI_FALSE;
    installed = true;
    duck::identity::watch_library("libmediandk.so", install_symbols);
    return JNI_TRUE;
}
