shader_type spatial;
render_mode skip_vertex_transform, cull_disabled, depth_draw_opaque;

uniform sampler2D diffuse_atlas : source_color, filter_nearest, repeat_enable;
uniform sampler2D normal_atlas : hint_normal, filter_nearest, repeat_enable;
uniform sampler2D mask_atlas : filter_nearest, repeat_enable;
uniform sampler2D frame_rect_lut : filter_nearest, repeat_disable;

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size_m = vec2(192.0, 192.0);

uniform float ground_eps = 0.03;
uniform float pass_bias = 0.0;

varying flat highp vec4 v_custom;
varying highp vec2 v_world_xz;
varying highp vec2 v_frame_uv;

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
	v_custom = INSTANCE_CUSTOM;

	int frame_idx = clamp(int(round(v_custom.r)), 0, 2047);
	uint g_u11 = uint(round(clamp(v_custom.g, 0.0, 2047.0)));
	int recoil_px = int((g_u11 >> 5u) & 15u);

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

	float u_norm = clamp(VERTEX.x + 0.5, 0.0, 1.0);
	float v_norm = 0.0;
	float y_local_m = 0.0;

	if (VERTEX.y > 0.5) {
		v_norm = 0.0;
		y_local_m = piv_y * METERS_PER_PX;
	} else if (VERTEX.y < -0.5) {
		v_norm = 1.0;
		y_local_m = (piv_y - float(h_px)) * METERS_PER_PX;
	} else {
		v_norm = piv_y / float(h_px);
		y_local_m = 0.0;
	}

	float x_local_m = (u_norm * float(w_px) - piv_x) * METERS_PER_PX;

	// Piecewise 2-row bent-quad orthographic view-ray depth offset (`SPEC.md` §3.1):
	float dz_view = (y_local_m < 0.0 ? (-y_local_m) * COT_30_DEG : y_local_m * TAN_30_DEG) + ground_eps + pass_bias;

	vec3 world_pivot = MODEL_MATRIX[3].xyz;
	v_world_xz = world_pivot.xz;

	vec3 view_pos = (VIEW_MATRIX * vec4(world_pivot, 1.0)).xyz;
	view_pos.x += x_local_m;
	view_pos.y += y_local_m + float(recoil_px) * 0.25 * METERS_PER_PX;
	view_pos.z += dz_view;
	VERTEX = view_pos;
	NORMAL = vec3(0.0, 0.0, 1.0);

	ivec2 atlas_sz = max(ivec2(1, 1), textureSize(diffuse_atlas, 0));
	v_frame_uv = vec2(u_norm, v_norm);
	UV = (vec2(float(atlas_x_px), float(atlas_y_px)) + vec2(u_norm * float(w_px), v_norm * float(h_px))) / vec2(atlas_sz);
}

void fragment() {
	vec4 diff = texture(diffuse_atlas, UV);
	vec4 mask = texture(mask_atlas, UV);

	uint g_u11 = uint(round(clamp(v_custom.g, 0.0, 2047.0)));
	uint b_u11 = uint(round(clamp(v_custom.b, 0.0, 2047.0)));
	uint a_u11 = uint(round(clamp(v_custom.a, 0.0, 2047.0)));

	float emissive_scale = float(g_u11 & 31u) / 23.0;
	uint fx_aura_mode = (g_u11 >> 9u) & 3u;

	uint stealth_alpha_u6 = b_u11 & 63u;
	bool is_frozen_ghost = ((b_u11 >> 6u) & 1u) != 0u;
	bool is_cloaked_friendly = ((b_u11 >> 7u) & 1u) != 0u;
	bool emp_disabled = ((b_u11 >> 8u) & 1u) != 0u;
	bool low_power_dim = ((b_u11 >> 9u) & 1u) != 0u;
	bool total_blackout = ((b_u11 >> 10u) & 1u) != 0u;

	uint build_y_clip_u8 = a_u11 & 255u;
	bool hit_flash = ((a_u11 >> 8u) & 1u) != 0u;
	uint damage_tier = (a_u11 >> 9u) & 3u;

	float out_alpha = diff.a;
	float scaffold_scanline = 0.0;

	if (build_y_clip_u8 < 255u) {
		float progress = float(build_y_clip_u8) / 255.0;
		float height_frac = 1.0 - v_frame_uv.y;
		if (height_frac > progress) {
			out_alpha = 0.0;
		} else if (progress - height_frac < 0.035) {
			scaffold_scanline = 1.0;
		}
	}

	if (stealth_alpha_u6 < 63u) {
		ivec2 atlas_sz = max(ivec2(1, 1), textureSize(diffuse_atlas, 0));
		ivec2 texel_xy = ivec2(floor(UV * vec2(atlas_sz)));
		float stipple = bayer4x4_threshold(texel_xy);
		if (float(stealth_alpha_u6) / 63.0 < stipple) {
			out_alpha = 0.0;
		}
	}

	ALPHA = out_alpha;
	ALPHA_SCISSOR_THRESHOLD = 0.5;

	// Compression-safe View-Space NORMAL reconstruction (`BC5`/`EAC_RG` safe, `SPEC.md` §3.1):
	vec2 nxy = texture(normal_atlas, UV).xy * 2.0 - 1.0;
	NORMAL = normalize(vec3(nxy, sqrt(max(0.0, 1.0 - dot(nxy, nxy)))));

	// Apply Okabe-Ito / High-Contrast TeamColor from built-in `COLOR` strictly through lossless `mask.r`:
	vec3 base_albedo = mix(diff.rgb, diff.rgb * COLOR.rgb * 1.38, mask.r);
	// Stronger 3D Voxel cavity/contact AO weight from lossless `mask.a`:
	float ao_factor = mix(0.42, 1.0, mask.a);
	base_albedo *= ao_factor;

	if (damage_tier == 1u) {
		base_albedo *= 0.88;
	} else if (damage_tier >= 2u) {
		base_albedo *= 0.72;
	}

	if (is_cloaked_friendly) {
		base_albedo = mix(base_albedo, vec3(0.28, 0.82, 0.96), 0.35);
	}
	if (is_frozen_ghost) {
		float lum = dot(base_albedo, vec3(0.299, 0.587, 0.114));
		base_albedo = mix(vec3(lum), vec3(0.36, 0.44, 0.58), 0.45) * 0.65;
	}

	// Dynamic `(map_w, map_h)` double-buffered Fog of War sampling:
	vec2 fow_uv = clamp(v_world_xz / max(vec2(1.0), map_world_size_m), vec2(0.0), vec2(1.0));
	float vis = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
	float fow_shade = mix(0.22, 1.0, smoothstep(0.15, 0.85, vis));
	base_albedo *= fow_shade;

	float final_emit = mask.g * emissive_scale;
	if (low_power_dim) {
		final_emit *= 0.5;
	}
	if (total_blackout || emp_disabled) {
		final_emit = 0.0;
	}

	vec3 emit_col = mix(diff.rgb, COLOR.rgb, 0.35) * final_emit * 1.6;
	if (emp_disabled) {
		emit_col += vec3(0.18, 0.56, 1.0) * 0.28;
	}
	if (fx_aura_mode == 1u) {
		emit_col += vec3(1.0, 0.62, 0.14) * 0.22;
	} else if (fx_aura_mode == 2u) {
		emit_col += vec3(0.22, 0.85, 0.98) * 0.22;
	} else if (fx_aura_mode == 3u) {
		emit_col += vec3(1.0, 0.22, 0.18) * 0.28;
	}
	if (scaffold_scanline > 0.5) {
		emit_col += vec3(0.24, 0.94, 0.72) * 0.85;
	}
	if (hit_flash) {
		base_albedo = mix(base_albedo, vec3(1.0), 0.72);
		emit_col += vec3(0.85);
	}

	ALBEDO = base_albedo;
	METALLIC = mask.b * 0.72;
	ROUGHNESS = mix(0.84, 0.28, mask.b);
	SPECULAR = mix(0.28, 0.68, mask.b) * mix(0.35, 1.0, mask.a);
	EMISSION = emit_col * fow_shade;
}
