// SPDX-License-Identifier: GPL-3.0-only
#include "vulkan.hpp"
#include "native_loader.hpp"

#include <vulkan/vulkan.h>

#include <dlfcn.h>

#include <atomic>
#include <cstddef>
#include <cstring>
#include <mutex>

#include "shadowhook.h"

namespace {
constexpr size_t kMaxPNextNodes = 64;

std::mutex lock;
std::mutex symbols_lock;
bool installed = false;
unsigned char device_uuid[VK_UUID_SIZE] = {};
unsigned char driver_uuid[VK_UUID_SIZE] = {};
unsigned char pipeline_uuid[VK_UUID_SIZE] = {};

std::atomic<bool> hooks_ready{false};

std::atomic<void *> sym_properties{nullptr};
std::atomic<void *> sym_properties2{nullptr};
std::atomic<void *> sym_properties2_khr{nullptr};

PFN_vkGetPhysicalDeviceProperties original_properties = nullptr;
PFN_vkGetPhysicalDeviceProperties2 original_properties2 = nullptr;
PFN_vkGetPhysicalDeviceProperties2 original_properties2_khr = nullptr;
PFN_vkGetInstanceProcAddr original_get_instance_proc_addr = nullptr;

std::atomic<PFN_vkGetPhysicalDeviceProperties> gipa_properties{nullptr};
std::atomic<PFN_vkGetPhysicalDeviceProperties2> gipa_properties2{nullptr};
std::atomic<PFN_vkGetPhysicalDeviceProperties2> gipa_properties2_khr{nullptr};

void apply_properties(VkPhysicalDeviceProperties *properties) {
    if (!properties) return;
    std::memcpy(properties->pipelineCacheUUID, pipeline_uuid, VK_UUID_SIZE);
}

void apply_properties2(VkPhysicalDeviceProperties2 *properties) {
    if (!properties) return;
    std::memcpy(properties->properties.pipelineCacheUUID, pipeline_uuid, VK_UUID_SIZE);
    size_t visited = 0;
    for (auto *item = reinterpret_cast<VkBaseOutStructure *>(properties->pNext);
         item && visited < kMaxPNextNodes; item = item->pNext, ++visited) {
        if (item->sType == VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES) {
            auto *ids = reinterpret_cast<VkPhysicalDeviceIDProperties *>(item);
            std::memcpy(ids->deviceUUID, device_uuid, VK_UUID_SIZE);
            std::memcpy(ids->driverUUID, driver_uuid, VK_UUID_SIZE);
        }
#ifdef VK_VERSION_1_2
        else if (item->sType == VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_PROPERTIES) {
            auto *vk11 = reinterpret_cast<VkPhysicalDeviceVulkan11Properties *>(item);
            std::memcpy(vk11->deviceUUID, device_uuid, VK_UUID_SIZE);
            std::memcpy(vk11->driverUUID, driver_uuid, VK_UUID_SIZE);
        }
#endif
    }
}

VKAPI_ATTR void VKAPI_CALL hooked_properties(VkPhysicalDevice device,
                                             VkPhysicalDeviceProperties *properties) {
    if (original_properties) original_properties(device, properties);
    apply_properties(properties);
}

VKAPI_ATTR void VKAPI_CALL hooked_properties2(VkPhysicalDevice device,
                                              VkPhysicalDeviceProperties2 *properties) {
    if (original_properties2) original_properties2(device, properties);
    apply_properties2(properties);
}

VKAPI_ATTR void VKAPI_CALL hooked_properties2_khr(VkPhysicalDevice device,
                                                  VkPhysicalDeviceProperties2 *properties) {
    if (original_properties2_khr) original_properties2_khr(device, properties);
    apply_properties2(properties);
}

VKAPI_ATTR void VKAPI_CALL gipa_hooked_properties(VkPhysicalDevice device,
                                                  VkPhysicalDeviceProperties *properties) {
    if (auto fn = gipa_properties.load(std::memory_order_acquire)) fn(device, properties);
    apply_properties(properties);
}

VKAPI_ATTR void VKAPI_CALL gipa_hooked_properties2(VkPhysicalDevice device,
                                                   VkPhysicalDeviceProperties2 *properties) {
    if (auto fn = gipa_properties2.load(std::memory_order_acquire)) fn(device, properties);
    apply_properties2(properties);
}

VKAPI_ATTR void VKAPI_CALL gipa_hooked_properties2_khr(VkPhysicalDevice device,
                                                       VkPhysicalDeviceProperties2 *properties) {
    if (auto fn = gipa_properties2_khr.load(std::memory_order_acquire)) fn(device, properties);
    apply_properties2(properties);
}

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL hooked_get_instance_proc_addr(VkInstance instance,
                                                                       const char *name) {
    if (!original_get_instance_proc_addr) return nullptr;
    PFN_vkVoidFunction fn = original_get_instance_proc_addr(instance, name);
    if (!fn || !name) return fn;
    void *raw = reinterpret_cast<void *>(fn);
    if (std::strcmp(name, "vkGetPhysicalDeviceProperties") == 0) {
        if (raw == sym_properties.load(std::memory_order_acquire) && original_properties) {
            return fn;
        }
        gipa_properties.store(reinterpret_cast<PFN_vkGetPhysicalDeviceProperties>(fn),
                              std::memory_order_release);
        return reinterpret_cast<PFN_vkVoidFunction>(gipa_hooked_properties);
    }
    if (std::strcmp(name, "vkGetPhysicalDeviceProperties2") == 0) {
        if (raw == sym_properties2.load(std::memory_order_acquire) && original_properties2) {
            return fn;
        }
        gipa_properties2.store(reinterpret_cast<PFN_vkGetPhysicalDeviceProperties2>(fn),
                               std::memory_order_release);
        return reinterpret_cast<PFN_vkVoidFunction>(gipa_hooked_properties2);
    }
    if (std::strcmp(name, "vkGetPhysicalDeviceProperties2KHR") == 0) {
        if ((raw == sym_properties2_khr.load(std::memory_order_acquire) && original_properties2_khr)
            || (raw == sym_properties2.load(std::memory_order_acquire) && original_properties2)) {
            return fn;
        }
        gipa_properties2_khr.store(reinterpret_cast<PFN_vkGetPhysicalDeviceProperties2>(fn),
                                   std::memory_order_release);
        return reinterpret_cast<PFN_vkVoidFunction>(gipa_hooked_properties2_khr);
    }
    return fn;
}

void install_symbols(void *handle) {
    if (!handle || hooks_ready.load(std::memory_order_acquire)) return;
    std::lock_guard guard(symbols_lock);
    if (hooks_ready.load(std::memory_order_relaxed)) return;
    bool any = false;
    auto *properties = dlsym(handle, "vkGetPhysicalDeviceProperties");
    if (properties) {
        sym_properties.store(properties, std::memory_order_release);
        if (shadowhook_hook_sym_addr(properties, reinterpret_cast<void *>(hooked_properties),
                                     reinterpret_cast<void **>(&original_properties))) {
            any = true;
        }
    }
    auto *properties2 = dlsym(handle, "vkGetPhysicalDeviceProperties2");
    auto *khr = dlsym(handle, "vkGetPhysicalDeviceProperties2KHR");
    if (properties2) {
        sym_properties2.store(properties2, std::memory_order_release);
        if (shadowhook_hook_sym_addr(properties2, reinterpret_cast<void *>(hooked_properties2),
                                     reinterpret_cast<void **>(&original_properties2))) {
            any = true;
        }
    }
    if (khr && khr != properties2) {
        sym_properties2_khr.store(khr, std::memory_order_release);
        if (shadowhook_hook_sym_addr(khr, reinterpret_cast<void *>(hooked_properties2_khr),
                                     reinterpret_cast<void **>(&original_properties2_khr))) {
            any = true;
        }
    }
    // Many Vulkan engines resolve physical-device entry points through
    // vkGetInstanceProcAddr rather than direct dlsym; intercept it too.
    auto *gipa = dlsym(handle, "vkGetInstanceProcAddr");
    if (gipa) {
        if (shadowhook_hook_sym_addr(gipa, reinterpret_cast<void *>(hooked_get_instance_proc_addr),
                                     reinterpret_cast<void **>(&original_get_instance_proc_addr))) {
            any = true;
        }
    }
    if (any) hooks_ready.store(true, std::memory_order_release);
}

bool copy(JNIEnv *env, jbyteArray array, unsigned char *destination) {
    if (!env || !array || env->GetArrayLength(array) != VK_UUID_SIZE) return false;
    env->GetByteArrayRegion(array, 0, VK_UUID_SIZE,
                            reinterpret_cast<jbyte *>(destination));
    if (env->ExceptionCheck()) {
        env->ExceptionClear();
        return false;
    }
    return true;
}
}  // namespace

extern "C" JNIEXPORT jboolean JNICALL
Java_dev_duck_toolbox_identity_IdentityHooks_installVulkan(
    JNIEnv *env, jclass, jbyteArray device, jbyteArray driver, jbyteArray pipeline) {
    std::lock_guard guard(lock);
    if (installed) return JNI_TRUE;
    if (!copy(env, device, device_uuid) || !copy(env, driver, driver_uuid)
        || !copy(env, pipeline, pipeline_uuid)) {
        return JNI_FALSE;
    }
    installed = true;
    duck::identity::watch_library("libvulkan.so", install_symbols);
    return JNI_TRUE;
}
