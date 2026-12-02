shader_type spatial;
render_mode skip_vertex_transform, cull_disabled, depth_draw_opaque;

uniform sampler2D vfx_atlas : source_color, filter_nearest, repeat_disable;
uniform sampler2D frame_rect_lut : filter_nearest, repeat_disable;

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size_m = vec2(192.0, 192.0);

uniform float ground_eps = 0.04;
uniform float pass_bias = 0.05;

varying flat highp vec4 v_custom;
varying highp vec2 v_world_xz;

const float METERS_PER_PX = 0.08838835; // sqrt(2.0) / 16.0 (sole 48x24 px tile diamond)
const float COT_30_DEG = 1.7320508;
const float TAN_30_DEG = 0.5773503;

float bayer4x4_threshold(ivec2 p) {
	int idx = (p.y & 3) * 4 + (p.x & 3);
	int b = 0;
	if (idx == 0) { b = 0; }
	else if (idx == 1) { b = 8; }
	else if (idx == 2) { b = 2; }
	else if (idx == 3) { b = 10; }
	else if (idx == 4) { b = 12; }
	else if (idx == 5) { b = 4; }
	else if (idx == 6) { b = 14; }
	else if (idx == 7) { b = 6; }
	else if (idx == 8) { b = 3; }
	else if (idx == 9) { b = 11; }
	else if (idx == 10) { b = 1; }
	else if (idx == 11) { b = 9; }
	else if (idx == 12) { b = 15; }
	else if (idx == 13) { b = 7; }
	else if (idx == 14) { b = 13; }
	else { b = 5; }
	return (float(b) + 0.5) / 16.0;
}

void vertex() {
	// Strictly 11-bit [0..2047] FP16-safe INSTANCE_CUSTOM packing:
	// R: frame_idx (0..2047)
	// G: alpha_or_intensity_u10 (bits 0..9) | (flip_x << 10)
	// B: scale_u10 (bits 0..9; 128 = 1.0x)
	// A: flags_u11 (bit 0: self_emissive, bit 1: ignore_fow_dim, bit 2: persistent_zone, bits 3..10: extra)
	v_custom = INSTANCE_CUSTOM;

	int frame_idx = clamp(int(round(v_custom.r)), 0, 2047);
	uint g_u11 = uint(round(clamp(v_custom.g, 0.0, 2047.0)));
	uint b_u11 = uint(round(clamp(v_custom.b, 0.0, 2047.0)));
	bool flip_x = ((g_u11 >> 10u) & 1u) != 0u;
	float scale_mult = float(max(1u, b_u11 & 1023u)) / 128.0;

	vec4 lut0 = texelFetch(frame_rect_lut, ivec2(frame_idx, 0), 0);
	vec4 lut1 = texelFetch(frame_rect_lut, ivec2(frame_idx, 1), 0);

	int atlas_x_px = int(round(lut0.r * 255.0)) + int(round(lut0.g * 255.0)) * 256;
	int atlas_y_px = int(round(lut0.b * 255.0)) + int(round(lut0.a * 255.0)) * 256;
	int w_px = max(1, int(round(lut1.r * 255.0)));
	int h_px = max(1, int(round(lut1.g * 255.0)));
	int piv_off_x = int(round(lut1.b * 255.0)) - 128;
	int piv_off_y = int(round(lut1.a * 255.0)) - 128;

	float piv_x = float(w_px) * 0.5 + float(piv_off_x);
	float piv_y = clamp(float(h_px) * 0.5 + float(piv_off_y), 1.0, max(1.0, float(h_px) - 1.0));

	float u_geom = clamp(VERTEX.x + 0.5, 0.0, 1.0);
	float u_tex = flip_x ? (1.0 - u_geom) : u_geom;
	float v_norm = 0.0;
	float y_local_m = 0.0;

	if (VERTEX.y > 0.5) {
		v_norm = 0.0;
		y_local_m = piv_y * METERS_PER_PX * scale_mult;
	} else if (VERTEX.y < -0.5) {
		v_norm = 1.0;
		y_local_m = (piv_y - float(h_px)) * METERS_PER_PX * scale_mult;
	} else {
		v_norm = piv_y / float(h_px);
		y_local_m = 0.0;
	}

	float x_local_m = (u_geom * float(w_px) - piv_x) * METERS_PER_PX * scale_mult;

	// Piecewise 2-row bent-quad orthographic view-ray depth offset matching pixel_sprite_25d_lit.gdshader:
	float dz_view = (y_local_m < 0.0 ? (-y_local_m) * COT_30_DEG : y_local_m * TAN_30_DEG) + ground_eps + pass_bias;

	vec3 world_pivot = MODEL_MATRIX[3].xyz;
	v_world_xz = world_pivot.xz;

	vec3 view_pos = (VIEW_MATRIX * vec4(world_pivot, 1.0)).xyz;
	view_pos.x += x_local_m;
	view_pos.y += y_local_m;
	view_pos.z += dz_view;
	VERTEX = view_pos;
	NORMAL = vec3(0.0, 0.0, 1.0);

	ivec2 atlas_sz = max(ivec2(1, 1), textureSize(vfx_atlas, 0));
	UV = (vec2(float(atlas_x_px), float(atlas_y_px)) + vec2(u_tex * float(w_px), v_norm * float(h_px))) / vec2(atlas_sz);
}

void fragment() {
	vec4 tex = texture(vfx_atlas, UV);

	uint g_u11 = uint(round(clamp(v_custom.g, 0.0, 2047.0)));
	uint a_u11 = uint(round(clamp(v_custom.a, 0.0, 2047.0)));
	float alpha_scale = clamp(float(g_u11 & 1023u) / 1023.0, 0.0, 1.0);
	bool self_emissive = (a_u11 & 1u) != 0u;
	bool ignore_fow_dim = (a_u11 & 2u) != 0u;

	// Procedural 4x4 Bayer stipple evaluated strictly in integer atlas-texel space
	// so ASTC 4x4 / ETC2 / S3TC block compression never blurs 1px stipple while preserving Hardware Z-Buffer.
	ivec2 atlas_sz = max(ivec2(1, 1), textureSize(vfx_atlas, 0));
	ivec2 atlas_px = ivec2(floor(UV * vec2(atlas_sz)));
	float bayer = bayer4x4_threshold(atlas_px);
	float eff_alpha = tex.a * alpha_scale * COLOR.a;
	float out_alpha = (eff_alpha >= 0.99) ? 1.0 : ((eff_alpha > bayer) ? 1.0 : 0.0);

	ALPHA = out_alpha;
	ALPHA_SCISSOR_THRESHOLD = 0.5;

	vec2 fow_uv = clamp(v_world_xz / max(vec2(1.0), map_world_size_m), vec2(0.0), vec2(1.0));
	float vis = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
	float fow_shade = ignore_fow_dim ? 1.0 : mix(0.28, 1.0, smoothstep(0.15, 0.85, vis));

	vec3 tinted = tex.rgb * COLOR.rgb * fow_shade;
	NORMAL = vec3(0.0, 0.0, 1.0);
	ALBEDO = tinted;
	METALLIC = 0.0;
	ROUGHNESS = 0.88;
	EMISSION = self_emissive ? (tinted * 1.15) : vec3(0.0);
}
