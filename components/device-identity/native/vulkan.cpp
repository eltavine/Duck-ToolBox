// SPDX-License-Identifier: GPL-3.0-only
#include "vulkan.hpp"

#include <vulkan/vulkan.h>

#include <android/dlext.h>
#include <dlfcn.h>

#include <atomic>
#include <cstring>
#include <mutex>

#include "shadowhook.h"

namespace {
std::mutex lock;
bool installed = false;
unsigned char device_uuid[VK_UUID_SIZE] = {};
unsigned char driver_uuid[VK_UUID_SIZE] = {};
unsigned char pipeline_uuid[VK_UUID_SIZE] = {};

PFN_vkGetPhysicalDeviceProperties original_properties = nullptr;
PFN_vkGetPhysicalDeviceProperties2 original_properties2 = nullptr;
PFN_vkGetPhysicalDeviceProperties2 original_properties2_khr = nullptr;
std::atomic<bool> hooks_ready{false};
using Dlopen = void *(*)(const char *, int);
using AndroidDlopenExt = void *(*)(const char *, int, const android_dlextinfo *);
Dlopen original_dlopen = nullptr;
AndroidDlopenExt original_android_dlopen_ext = nullptr;

void hooked_properties(VkPhysicalDevice, VkPhysicalDeviceProperties *);
void hooked_properties2(VkPhysicalDevice, VkPhysicalDeviceProperties2 *);
void hooked_properties2_khr(VkPhysicalDevice, VkPhysicalDeviceProperties2 *);

bool is_vulkan(const char *name) {
    return name && std::strstr(name, "libvulkan.so") != nullptr;
}

void install_symbols(void *handle) {
    if (!handle || hooks_ready.exchange(true)) return;
    auto *properties = dlsym(handle, "vkGetPhysicalDeviceProperties");
    if (properties) {
        shadowhook_hook_sym_addr(properties, reinterpret_cast<void *>(hooked_properties),
                                 reinterpret_cast<void **>(&original_properties));
    }
    auto *properties2 = dlsym(handle, "vkGetPhysicalDeviceProperties2");
    auto *khr = dlsym(handle, "vkGetPhysicalDeviceProperties2KHR");
    if (properties2) {
        shadowhook_hook_sym_addr(properties2, reinterpret_cast<void *>(hooked_properties2),
                                 reinterpret_cast<void **>(&original_properties2));
    }
    if (khr && khr != properties2) {
        shadowhook_hook_sym_addr(khr, reinterpret_cast<void *>(hooked_properties2_khr),
                                 reinterpret_cast<void **>(&original_properties2_khr));
    }
}

void *hooked_dlopen(const char *name, int flags) {
    void *handle = original_dlopen(name, flags);
    if (handle && is_vulkan(name)) install_symbols(handle);
    return handle;
}

void *hooked_android_dlopen_ext(const char *name, int flags, const android_dlextinfo *info) {
    void *handle = original_android_dlopen_ext(name, flags, info);
    if (handle && is_vulkan(name)) install_symbols(handle);
    return handle;
}

void hooked_properties(VkPhysicalDevice device, VkPhysicalDeviceProperties *properties) {
    if (original_properties) original_properties(device, properties);
    if (properties) std::memcpy(properties->pipelineCacheUUID, pipeline_uuid, VK_UUID_SIZE);
}

void apply_properties2(VkPhysicalDeviceProperties2 *properties) {
    if (!properties) return;
    std::memcpy(properties->properties.pipelineCacheUUID, pipeline_uuid, VK_UUID_SIZE);
    for (auto *item = reinterpret_cast<VkBaseOutStructure *>(properties->pNext); item;
         item = item->pNext) {
        if (item->sType != VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES) continue;
        auto *ids = reinterpret_cast<VkPhysicalDeviceIDProperties *>(item);
        std::memcpy(ids->deviceUUID, device_uuid, VK_UUID_SIZE);
        std::memcpy(ids->driverUUID, driver_uuid, VK_UUID_SIZE);
    }
}

void hooked_properties2(VkPhysicalDevice device, VkPhysicalDeviceProperties2 *properties) {
    if (original_properties2) original_properties2(device, properties);
    apply_properties2(properties);
}

void hooked_properties2_khr(VkPhysicalDevice device,
                            VkPhysicalDeviceProperties2 *properties) {
    if (original_properties2_khr) original_properties2_khr(device, properties);
    apply_properties2(properties);
}

bool copy(JNIEnv *env, jbyteArray array, unsigned char *destination) {
    if (!array || env->GetArrayLength(array) != VK_UUID_SIZE) return false;
    env->GetByteArrayRegion(array, 0, VK_UUID_SIZE,
                            reinterpret_cast<jbyte *>(destination));
    return !env->ExceptionCheck();
}
}

extern "C" JNIEXPORT jboolean JNICALL
Java_dev_duck_toolbox_identity_IdentityHooks_installVulkan(
    JNIEnv *env, jclass, jbyteArray device, jbyteArray driver, jbyteArray pipeline) {
    if (!copy(env, device, device_uuid) || !copy(env, driver, driver_uuid)
        || !copy(env, pipeline, pipeline_uuid)) {
        return JNI_FALSE;
    }
    std::lock_guard guard(lock);
    if (installed) return JNI_TRUE;
    installed = true;

    // Never force libvulkan into an app that does not use it: that would add a
    // detectable mapping. Hook the loader entry points and attach when the app
    // itself opens libvulkan, or immediately if it is already mapped.
    if (void *loaded = dlopen("libvulkan.so", RTLD_NOW | RTLD_NOLOAD)) {
        install_symbols(loaded);
        dlclose(loaded);
    }
    shadowhook_hook_sym_name("libdl.so", "dlopen", reinterpret_cast<void *>(hooked_dlopen),
                             reinterpret_cast<void **>(&original_dlopen));
    shadowhook_hook_sym_name("libdl.so", "android_dlopen_ext",
                             reinterpret_cast<void *>(hooked_android_dlopen_ext),
                             reinterpret_cast<void **>(&original_android_dlopen_ext));
    return JNI_TRUE;
}
