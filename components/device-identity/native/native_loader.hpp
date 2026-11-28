// SPDX-License-Identifier: GPL-3.0-only
#pragma once

namespace duck::identity {

using LibraryCallback = void (*)(void *handle);

// Registers a listener invoked when a library whose name contains `soname` is
// loaded via dlopen/android_dlopen_ext, or immediately if already mapped via
// RTLD_NOLOAD. Never forces a library to be loaded into an app that does not
// use it. Uses one shared ShadowHook registration on libdl.so so multiple
// native surfaces remain compatible with SHADOWHOOK_MODE_UNIQUE.
void watch_library(const char *soname, LibraryCallback callback);

}  // namespace duck::identity
