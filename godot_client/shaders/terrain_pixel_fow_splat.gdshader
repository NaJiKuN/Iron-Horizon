shader_type spatial;
render_mode cull_back, depth_draw_opaque;

uniform sampler2D biome_tile_atlas : source_color, filter_nearest, repeat_enable;
uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size_m = vec2(192.0, 192.0);

uniform vec4 build_preview_rect_m = vec4(-1000.0, -1000.0, 0.0, 0.0); // xy = min_xz, zw = size_xz
uniform int build_preview_valid = 0; // 0 = off, 1 = valid green, 2 = invalid red
uniform vec4 radius_ring_m = vec4(-1000.0, -1000.0, 0.0, 0.0); // xy = center_xz, z = build_radius_m, w = weapon_range_m

// `source_color` uniforms ensure Godot 4 converts sRGB -> Linear on Vulkan Mobile
// and preserves sRGB on GLES3 Compatibility, giving exact cross-backend parity.
uniform vec4 biome_color_0 : source_color = vec4(0.32, 0.44, 0.29, 1.0); // Temperate tactical steppe
uniform vec4 biome_color_1 : source_color = vec4(0.56, 0.49, 0.35, 1.0); // Arid ochre basin
uniform vec4 biome_color_2 : source_color = vec4(0.41, 0.45, 0.40, 1.0); // Highland slate ridge
uniform vec4 biome_color_3 : source_color = vec4(0.46, 0.40, 0.35, 1.0); // Industrial tarmac / canyon
uniform vec4 cliff_stone_color : source_color = vec4(0.28, 0.30, 0.34, 1.0);
uniform vec4 ore_sheen_color : source_color = vec4(0.74, 0.62, 0.24, 1.0);
uniform vec4 ramp_concrete_color : source_color = vec4(0.52, 0.54, 0.50, 1.0);
uniform vec4 grid_darken_tint : source_color = vec4(0.88, 0.88, 0.88, 1.0);
uniform vec4 fow_unexplored_tint : source_color = vec4(0.14, 0.16, 0.18, 1.0);
uniform vec4 fow_shroud_tint : source_color = vec4(0.44, 0.46, 0.48, 1.0);
uniform vec4 preview_valid_color : source_color = vec4(0.18, 0.96, 0.48, 1.0);
uniform vec4 preview_invalid_color : source_color = vec4(0.98, 0.24, 0.20, 1.0);
uniform vec4 build_ring_color : source_color = vec4(0.24, 0.84, 0.98, 1.0);
uniform vec4 range_ring_color : source_color = vec4(0.98, 0.68, 0.18, 1.0);

varying highp vec3 v_world_pos;

void vertex() {
	v_world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	// Decode 4-biome tactical pixel palette from vertex metadata (`COLOR.r = biome/7`, `g = feature`, `a = cliff_shade`):
	int biome_id = int(round(COLOR.r * 7.0)) & 3;
	vec3 biome_rgb = biome_color_0.rgb;
	if (biome_id == 1) {
		biome_rgb = biome_color_1.rgb;
	} else if (biome_id == 2) {
		biome_rgb = biome_color_2.rgb;
	} else if (biome_id == 3) {
		biome_rgb = biome_color_3.rgb;
	}
	if (COLOR.a < 0.90) {
		// Stepped cliff vertical face stone tint
		biome_rgb = mix(cliff_stone_color.rgb, biome_rgb * 0.65, COLOR.a);
	} else if (COLOR.g > 0.65) {
		// Ore deposit ground sheen
		biome_rgb = mix(biome_rgb, ore_sheen_color.rgb, 0.32);
	} else if (COLOR.g > 0.18 && COLOR.g < 0.35) {
		// Concrete tactical ramp surface
		biome_rgb = mix(biome_rgb, ramp_concrete_color.rgb, 0.45);
	}

	// Nearest-neighbor crisp pixel detail over 4-biome palette:
	vec2 tile_uv = fract(v_world_pos.xz / 3.0);
	vec3 tex_detail = texture(biome_tile_atlas, tile_uv).rgb;
	vec3 base_rgb = biome_rgb * mix(vec3(0.88), vec3(1.12), tex_detail);

	// Crisp subtle 1px tile edge grid at tile boundaries (`3.0m` logical tiles):
	vec2 edge_dist = min(tile_uv, 1.0 - tile_uv);
	float grid_line = 1.0 - smoothstep(0.0, 0.025, min(edge_dist.x, edge_dist.y));
	base_rgb *= mix(vec3(1.0), grid_darken_tint.rgb, grid_line);

	vec3 overlay_emit = vec3(0.0);

	// Shader-projected Build Footprint grid (`green/red` over 3D terrain elevation):
	if (build_preview_valid > 0) {
		vec2 rel = v_world_pos.xz - build_preview_rect_m.xy;
		if (rel.x >= 0.0 && rel.y >= 0.0 && rel.x <= build_preview_rect_m.z && rel.y <= build_preview_rect_m.w) {
			vec3 pcol = (build_preview_valid == 1) ? preview_valid_color.rgb : preview_invalid_color.rgb;
			float cell_border = 1.0 - smoothstep(0.0, 0.06, min(edge_dist.x, edge_dist.y));
			base_rgb = mix(base_rgb, pcol, 0.32 + 0.35 * cell_border);
			overlay_emit += pcol * (0.20 + 0.35 * cell_border);
		}
	}

	// Shader-projected Build Radius (`12t`/`5t`) & Weapon Range tactical rings:
	if (radius_ring_m.z > 0.5) {
		float d_build = abs(length(v_world_pos.xz - radius_ring_m.xy) - radius_ring_m.z);
		if (d_build < 0.22) {
			overlay_emit += build_ring_color.rgb * (1.0 - d_build / 0.22) * 0.65;
		}
	}
	if (radius_ring_m.w > 0.5) {
		float d_range = abs(length(v_world_pos.xz - radius_ring_m.xy) - radius_ring_m.w);
		if (d_range < 0.20) {
			overlay_emit += range_ring_color.rgb * (1.0 - d_range / 0.20) * 0.65;
		}
	}

	// Double-buffered `60 FPS` dynamic `(map_w, map_h)` Fog of War (`0=Unexplored, 0.5=Shroud, 1.0=Visual`):
	vec2 fow_uv = clamp(v_world_pos.xz / max(vec2(1.0), map_world_size_m), vec2(0.0), vec2(1.0));
	float fow_val = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
	vec3 fow_tint = (fow_val < 0.25)
		? mix(fow_unexplored_tint.rgb, fow_shroud_tint.rgb, fow_val / 0.25)
		: mix(fow_shroud_tint.rgb, vec3(1.0), (fow_val - 0.25) / 0.75);

	ALBEDO = base_rgb * fow_tint;
	ROUGHNESS = 0.92;
	METALLIC = 0.04;
	EMISSION = overlay_emit * max(fow_shroud_tint.rgb, fow_tint);
}
