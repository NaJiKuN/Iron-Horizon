#pragma once

#include <godot_cpp/core/class_db.hpp>

namespace iron_horizon::gdext {

void InitializeIronHorizonModule(godot::ModuleInitializationLevel p_level);
void UninitializeIronHorizonModule(godot::ModuleInitializationLevel p_level);

}  // namespace iron_horizon::gdext
