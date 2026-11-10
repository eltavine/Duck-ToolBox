// SPDX-License-Identifier: GPL-3.0-only
#pragma once
#include "settings.hpp"

namespace pif {
class PrivateProperties {
public:
    bool prepare(const Settings &settings);
    size_t size() const { return expected.size(); }
    bool patched() const { return applied; }
    size_t matching() const;
    const std::string *planned(std::string_view key) const {
        const auto found = expected.find(key);
        return found == expected.end() ? nullptr : &found->second;
    }
private:
    PropertyValues expected;
    bool applied = false;
};
}
