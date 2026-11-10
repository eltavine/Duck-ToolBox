// SPDX-License-Identifier: GPL-3.0-only
#pragma once
#include <jni.h>
#include <string>
#include "settings.hpp"
namespace pif {
class PrivateProperties;
nlohmann::json observationPlan(const Settings &settings, const PrivateProperties &properties);
void observe(JNIEnv *env, const std::string &raw, const std::string &process,
             const std::string &boot, const std::string &start, bool propertyHook,
             size_t privateRequested = 0, size_t privateMatching = 0,
             const nlohmann::json &planned = nlohmann::json::object(),
             std::string_view propertyPath = {});
std::string processStart();
std::string bootIdentity();
}
