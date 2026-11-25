#include "register_types.hpp"

#include <gdextension_interface.h>
#include <godot_cpp/core/defs.hpp>
#include <godot_cpp/godot.hpp>

#include "sim_bridge_node.hpp"

namespace iron_horizon::gdext {

void InitializeIronHorizonModule(godot::ModuleInitializationLevel p_level) {
    if (p_level != godot::MODULE_INITIALIZATION_LEVEL_SCENE) {
        return;
    }
    GDREGISTER_CLASS(IronHorizonSimBridge);
}

void UninitializeIronHorizonModule(godot::ModuleInitializationLevel p_level) {
    if (p_level != godot::MODULE_INITIALIZATION_LEVEL_SCENE) {
        return;
    }
}

}  // namespace iron_horizon::gdext

extern "C" {

GDExtensionBool GDE_EXPORT
iron_horizon_library_init(GDExtensionInterfaceGetProcAddress p_get_proc_address,
                          const GDExtensionClassLibraryPtr p_library,
                          GDExtensionInitialization* r_initialization) {
    godot::GDExtensionBinding::InitObject init_obj(p_get_proc_address, p_library, r_initialization);

    init_obj.register_initializer(iron_horizon::gdext::InitializeIronHorizonModule);
    init_obj.register_terminator(iron_horizon::gdext::UninitializeIronHorizonModule);
    init_obj.set_minimum_library_initialization_level(godot::MODULE_INITIALIZATION_LEVEL_SCENE);

    return init_obj.init();
}

}  // extern "C"
