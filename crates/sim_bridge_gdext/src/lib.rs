#![deny(unsafe_code)]

pub mod asset_manifest_loader;
pub mod coords_and_picking;
#[cfg(feature = "dev_inspector")]
pub mod dev_inspector;
pub mod greybox_pixel_atlas_factory;
pub mod infantry_modular_rig;
pub mod multimesh_pools;
pub mod net;
pub mod sim_bridge_node;
pub mod terrain_chunk_builder;
pub mod vfx_renderer;
pub mod visual_material_binder;

pub use sim_bridge_node::IronHorizonSimBridge;

/// Sole permitted GDExtension entry-point submodule in `sim_bridge_gdext` (`AGENTS.md` §1).
#[allow(unsafe_code)]
mod gdext_entry {
    use godot::prelude::*;

    struct IronHorizonExtension;

    #[gdextension]
    unsafe impl ExtensionLibrary for IronHorizonExtension {}
}
