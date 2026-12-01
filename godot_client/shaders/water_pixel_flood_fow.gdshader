shader_type spatial;
render_mode cull_disabled, depth_draw_opaque;

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size_m = vec2(192.0, 192.0);
uniform float wave_time_sec = 0.0;

// `source_color` uniforms ensure Vulkan Mobile (sRGB -> Linear) and GLES3 (sRGB) render identically.
uniform vec4 shallow_water_color : source_color = vec4(0.14, 0.48, 0.56, 1.0);
uniform vec4 deep_water_color : source_color = vec4(0.07, 0.24, 0.45, 1.0);
uniform vec4 flood_water_color : source_color = vec4(0.18, 0.42, 0.54, 1.0);
uniform vec4 crest_foam_color : source_color = vec4(0.56, 0.86, 0.96, 1.0);
uniform vec4 fow_unexplored_tint : source_color = vec4(0.14, 0.16, 0.18, 1.0);
uniform vec4 fow_shroud_tint : source_color = vec4(0.44, 0.46, 0.48, 1.0);

varying highp vec3 v_world_pos;

void vertex() {
	v_world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	// Decode packed water metadata from vertex COLOR (`R=depth_class`, `G=flood_wave`, `B=foam`)
	// using thresholds invariant across sRGB (GLES3) and Linear (Vulkan Mobile) vertex attributes:
	float is_deep = step(0.70, COLOR.r);
	float is_flood = step(0.10, COLOR.g);
	float has_high_foam = step(0.45, COLOR.b);

	vec3 base_water = mix(shallow_water_color.rgb, deep_water_color.rgb, is_deep);
	base_water = mix(base_water, flood_water_color.rgb, is_flood * 0.85);

	// Quantized pixel-art ripple crests (`48x24 px` dimetric aesthetic, zero blurry gradients):
	ivec2 px_cell = ivec2(floor(v_world_pos.xz * 4.0));
	float phase = sin(float(px_cell.x) * 0.45 + wave_time_sec * 2.4)
		+ cos(float(px_cell.y) * 0.45 - wave_time_sec * 1.9);
	float crest_thresh = mix(1.42, 1.08, has_high_foam);
	float crest = step(crest_thresh, phase);

	vec3 water_rgb = mix(base_water, crest_foam_color.rgb, crest * mix(0.28, 0.48, has_high_foam));

	// Dynamic `(map_w, map_h)` double-buffered Fog of War sampling matching terrain shader parity:
	vec2 fow_uv = clamp(v_world_pos.xz / max(vec2(1.0), map_world_size_m), vec2(0.0), vec2(1.0));
	float fow_val = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
	vec3 fow_tint = (fow_val < 0.25)
		? mix(fow_unexplored_tint.rgb, fow_shroud_tint.rgb, fow_val / 0.25)
		: mix(fow_shroud_tint.rgb, vec3(1.0), (fow_val - 0.25) / 0.75);

	ALBEDO = water_rgb * fow_tint;
	ROUGHNESS = 0.65;
	METALLIC = 0.05;
	EMISSION = crest_foam_color.rgb * (crest * mix(0.10, 0.20, is_flood)) * fow_tint;
}
