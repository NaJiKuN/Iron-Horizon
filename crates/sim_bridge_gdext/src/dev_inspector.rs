use core_sim::SimulationWorld;
use godot::classes::RenderingServer;
use godot::classes::rendering_server::RenderingInfo;
use godot::prelude::*;

use crate::sim_bridge_node::{IronHorizonSimBridge, format_split_sub_hashes_hex_map};

/// Opt-in diagnostic inspector strictly gated behind `#[cfg(feature = "dev_inspector")]` (`default = []`).
/// Excluded `100%` from default production/PAD release binaries and completely absent from `core_sim`.
#[godot_api(secondary)]
impl IronHorizonSimBridge {
    #[func]
    pub fn dump_dev_frame_inspection_json(&self) -> GString {
        let tick = self.current_tick();
        let hashes = self
            .sim_world_ref()
            .map(SimulationWorld::compute_hashes)
            .unwrap_or_default();
        let hex = format_split_sub_hashes_hex_map(&hashes);

        let cf = self.curr_frame_ref();
        let fow_total = (cf.fow_width as usize) * (cf.fow_height as usize);

        let rs = RenderingServer::singleton();
        let draw_calls = rs.get_rendering_info(RenderingInfo::TOTAL_DRAW_CALLS_IN_FRAME);
        let primitives = rs.get_rendering_info(RenderingInfo::TOTAL_PRIMITIVES_IN_FRAME);
        let objects = rs.get_rendering_info(RenderingInfo::TOTAL_OBJECTS_IN_FRAME);
        let tex_mem = rs.get_rendering_info(RenderingInfo::TEXTURE_MEM_USED);
        let buf_mem = rs.get_rendering_info(RenderingInfo::BUFFER_MEM_USED);
        let video_mem = rs.get_rendering_info(RenderingInfo::VIDEO_MEM_USED);

        let mut pools_json = String::new();
        let mut logical_atlas_vram_bytes: u64 = 0;
        if let Some(pools) = self.multimesh_pools_ref() {
            logical_atlas_vram_bytes = pools.plan.total_entity_atlas_vram_bytes();
            for (idx, b) in pools.buckets.iter().enumerate() {
                if idx > 0 {
                    pools_json.push(',');
                }
                pools_json.push_str(&format!(
                    "{{\"bucket\":\"{:?}\",\"visible\":{},\"capacity\":{},\"loaded_in_vram\":{}}}",
                    b.key, b.visible_count, b.allocated_capacity, b.loaded_in_vram
                ));
            }
        }

        let json = format!(
            concat!(
                "{{",
                "\"tick\":{},",
                "\"fow_dimensions\":[{},{}],",
                "\"split_sub_hashes\":{{",
                "\"world\":\"{}\",\"entities\":\"{}\",\"economy\":\"{}\",",
                "\"projectiles\":\"{}\",\"sensors\":\"{}\",\"prng\":\"{}\",\"terrain\":\"{}\"",
                "}},",
                "\"render_frame_slices\":{{",
                "\"entities\":[{},{}],",
                "\"projectiles\":[{},{}],",
                "\"radar_blips\":[{},{}],",
                "\"fow_r8_grid\":[{},{}],",
                "\"vfx_events\":[{},{}],",
                "\"audio_events\":[{},{}],",
                "\"production_queues\":[{},{}],",
                "\"tactical_pings\":[{},{}],",
                "\"waypoint_segments\":[{},{}],",
                "\"rally_points\":[{},{}]",
                "}},",
                "\"logical_entity_atlas_vram_bytes\":{},",
                "\"external_hot_swap_atlases_loaded\":{},",
                "\"rendering_server\":{{",
                "\"draw_calls\":{},\"primitives\":{},\"objects\":{},",
                "\"texture_mem_bytes\":{},\"buffer_mem_bytes\":{},\"video_mem_bytes\":{}",
                "}},",
                "\"multimesh_pools\":[{}]",
                "}}"
            ),
            tick,
            cf.fow_width,
            cf.fow_height,
            hex["world"],
            hex["entities"],
            hex["economy"],
            hex["projectiles"],
            hex["sensors"],
            hex["prng"],
            hex["terrain"],
            cf.visible_entity_count,
            cf.entities.len(),
            cf.projectile_count,
            cf.projectiles.len(),
            cf.radar_blip_count,
            cf.radar_blips.len(),
            fow_total,
            cf.fow_r8_grid.len(),
            cf.vfx_event_count,
            cf.vfx_events.len(),
            cf.audio_event_count,
            cf.audio_events.len(),
            cf.production_queue_count,
            cf.production_queues.len(),
            cf.tactical_ping_count,
            cf.tactical_pings.len(),
            cf.waypoint_segment_count,
            cf.waypoint_segments.len(),
            cf.rally_point_count,
            cf.rally_points.len(),
            logical_atlas_vram_bytes,
            self.external_hot_swap_atlas_count(),
            draw_calls,
            primitives,
            objects,
            tex_mem,
            buf_mem,
            video_mem,
            pools_json
        );

        GString::from(&json)
    }
}
