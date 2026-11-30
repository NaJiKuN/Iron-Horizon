shader_type spatial;
render_mode cull_disabled, depth_draw_opaque;

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size_m = vec2(192.0, 192.0);
uniform float wave_time_sec = 0.0;

varying highp vec3 v_world_pos;

void vertex() {
	v_world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	// Quantized pixel-art ripple steps (`48x24 px` dimetric aesthetic, zero blurry gradients):
	ivec2 px_cell = ivec2(floor(v_world_pos.xz * 4.0));
	float phase = sin(float(px_cell.x) * 0.45 + wave_time_sec * 2.4)
		+ cos(float(px_cell.y) * 0.45 - wave_time_sec * 1.9);
	float crest = step(1.35, phase);

	vec3 water_rgb = mix(COLOR.rgb, vec3(0.42, 0.80, 0.94), crest * 0.35);

	vec2 fow_uv = clamp(v_world_pos.xz / max(vec2(1.0), map_world_size_m), vec2(0.0), vec2(1.0));
	float fow_val = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
	float shade = (fow_val < 0.25)
		? mix(0.08, 0.40, fow_val / 0.25)
		: mix(0.40, 1.0, (fow_val - 0.25) / 0.75);

	ALBEDO = water_rgb * shade;
	ROUGHNESS = 0.24;
	METALLIC = 0.18;
	EMISSION = vec3(0.05, 0.16, 0.24) * crest * shade;
}
