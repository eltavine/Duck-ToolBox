// SPDX-License-Identifier: GPL-3.0-only
#include "native_loader.hpp"

#include <android/dlext.h>
#include <dlfcn.h>

#include <atomic>
#include <cstring>
#include <mutex>

#include "shadowhook.h"

namespace duck::identity {
namespace {
constexpr size_t kMaxListeners = 4;

struct Listener {
    const char *soname;
    LibraryCallback callback;
};

std::mutex lock;
bool dlopen_hooked = false;
Listener listeners[kMaxListeners] = {};
std::atomic<size_t> listener_count{0};

using Dlopen = void *(*)(const char *, int);
using AndroidDlopenExt = void *(*)(const char *, int, const android_dlextinfo *);
Dlopen original_dlopen = nullptr;
AndroidDlopenExt original_android_dlopen_ext = nullptr;

void notify_loaded(const char *name, void *handle) {
    if (!name || !handle) return;
    // Match exact basename (e.g. "libvulkan.so" or "/system/lib64/libvulkan.so")
    // rather than substring so unrelated app libraries cannot falsely trigger.
    const char *slash = std::strrchr(name, '/');
    const char *base = slash ? slash + 1 : name;
    size_t count = listener_count.load(std::memory_order_acquire);
    for (size_t index = 0; index < count; ++index) {
        if (listeners[index].soname && std::strcmp(base, listeners[index].soname) == 0) {
            listeners[index].callback(handle);
        }
    }
}

void *hooked_dlopen(const char *name, int flags) {
    if (!original_dlopen) return nullptr;
    void *handle = original_dlopen(name, flags);
    if (handle) notify_loaded(name, handle);
    return handle;
}

void *hooked_android_dlopen_ext(const char *name, int flags, const android_dlextinfo *info) {
    if (!original_android_dlopen_ext) return nullptr;
    void *handle = original_android_dlopen_ext(name, flags, info);
    if (handle) notify_loaded(name, handle);
    return handle;
}
}  // namespace

void watch_library(const char *soname, LibraryCallback callback) {
    if (!soname || !callback) return;
    Dlopen probe = nullptr;
    {
        std::lock_guard guard(lock);
        size_t count = listener_count.load(std::memory_order_relaxed);
        for (size_t index = 0; index < count; ++index) {
            if (listeners[index].soname && std::strcmp(listeners[index].soname, soname) == 0) {
                return;
            }
        }
        if (count < kMaxListeners) {
            listeners[count] = Listener{soname, callback};
            listener_count.store(count + 1, std::memory_order_release);
        }
        if (!dlopen_hooked) {
            dlopen_hooked = true;
            shadowhook_hook_sym_name("libdl.so", "dlopen",
                                     reinterpret_cast<void *>(hooked_dlopen),
                                     reinterpret_cast<void **>(&original_dlopen));
            shadowhook_hook_sym_name("libdl.so", "android_dlopen_ext",
                                     reinterpret_cast<void *>(hooked_android_dlopen_ext),
                                     reinterpret_cast<void **>(&original_android_dlopen_ext));
        }
        probe = original_dlopen;
    }

    // Attach immediately if the library is already mapped, without forcing it
    // into an application process that never uses it.
    void *loaded = probe ? probe(soname, RTLD_NOW | RTLD_NOLOAD)
                         : dlopen(soname, RTLD_NOW | RTLD_NOLOAD);
    if (loaded) {
        callback(loaded);
        dlclose(loaded);
    }
}

}  // namespace duck::identity
