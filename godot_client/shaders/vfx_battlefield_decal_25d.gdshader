shader_type spatial;
render_mode unshaded, cull_disabled, blend_mix, depth_draw_never;

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size_m = vec2(192.0, 192.0);

varying flat highp vec4 v_custom;
varying highp vec2 v_world_xz;

void vertex() {
	// Strictly 11-bit [0..2047] FP16-safe INSTANCE_CUSTOM packing:
	// R: decal_kind (0=ScorchCrater, 1=TankTread, 2=WaterWake, 3=NightHeadlightCone, 4=SuperweaponTelegraphRing, 5=LightSplash, 6=GroundFissure)
	// G: fade_or_age_u11 (0..2047)
	// B: variant_or_intensity_u11 (0..2047)
	// A: flags_u11 (bit 0: ignore_fow_dim)
	v_custom = INSTANCE_CUSTOM;
	vec3 world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	v_world_xz = world_pos.xz;
}

void fragment() {
	int kind = int(round(clamp(v_custom.r, 0.0, 2047.0)));
	highp float fade_norm = clamp(v_custom.g / 2047.0, 0.0, 1.0);
	highp float var_norm = clamp(v_custom.b / 2047.0, 0.0, 1.0);
	uint a_u11 = uint(round(clamp(v_custom.a, 0.0, 2047.0)));
	bool ignore_fow_dim = (a_u11 & 1u) != 0u;

	ivec2 px = ivec2(floor(UV * 16.0));
	vec2 q_uv = (vec2(px) + 0.5) / 16.0;
	vec2 p = q_uv * 2.0 - 1.0;
	float dist = length(p);

	vec3 out_rgb = COLOR.rgb;
	float out_a = 0.0;

	if (kind == 0) {
		// Scorch / Crater pixel decal
		float checker = float((px.x + px.y) & 1);
		if (dist <= 0.85) {
			float rim = smoothstep(0.45, 0.85, dist);
			out_rgb = mix(COLOR.rgb * 0.42, COLOR.rgb * 0.78, rim);
			out_a = COLOR.a * fade_norm * mix(0.82, 0.38, rim) * mix(0.85, 1.0, checker);
		}
	} else if (kind == 1) {
		// Tank Tread double-track pixel imprint
		float track_l = step(0.15, q_uv.x) * step(q_uv.x, 0.36);
		float track_r = step(0.64, q_uv.x) * step(q_uv.x, 0.85);
		float ribs = float(px.y & 1);
		out_a = COLOR.a * fade_norm * (track_l + track_r) * mix(0.35, 0.75, ribs);
	} else if (kind == 2) {
		// Naval / Amphibious Water Wake V-chevron foam
		float y_prog = q_uv.y; // 0 = bow, 1 = stern trail
		float v_edge = abs(abs(q_uv.x - 0.5) - (0.08 + y_prog * 0.36));
		float chevron = 1.0 - step(0.11, v_edge);
		float ripple = float((px.x ^ px.y) & 1);
		out_rgb = mix(COLOR.rgb, vec3(0.85, 0.96, 1.0), 0.65);
		out_a = COLOR.a * fade_norm * chevron * (1.0 - y_prog * 0.55) * mix(0.6, 1.0, ripple);
	} else if (kind == 3) {
		// FoW-gated Night Headlight cone projecting along +Z (q_uv.y = 0 at origin -> 1 at far cone)
		float half_w = mix(0.06, 0.46, q_uv.y);
		float in_cone = 1.0 - smoothstep(half_w * 0.75, half_w, abs(q_uv.x - 0.5));
		float falloff = (1.0 - q_uv.y) * (1.0 - q_uv.y * 0.5);
		float stip = float(((px.x & 1) == 0) || ((px.y & 1) == 0));
		out_a = COLOR.a * fade_norm * in_cone * falloff * mix(0.7, 1.0, stip);
	} else if (kind == 4) {
		// Superweapon / Strike Telegraph Ground Ring
		float ring_r = 0.84;
		float ring = 1.0 - smoothstep(0.04, 0.14, abs(dist - ring_r));
		float inner_cross = (abs(p.x) < 0.08 || abs(p.y) < 0.08) ? step(dist, 0.45) * 0.55 : 0.0;
		out_a = COLOR.a * fade_norm * max(ring, inner_cross);
	} else if (kind == 5) {
		// Dynamic Ground Light-Splash decal
		if (dist <= 0.92) {
			out_a = COLOR.a * fade_norm * (1.0 - dist / 0.92) * (0.5 + 0.5 * var_norm);
		}
	} else {
		// Eclipse Tectonic Ground Fissure scar
		float zig = 0.5 + 0.16 * sin(q_uv.y * 12.56 + var_norm * 6.28);
		float crack = 1.0 - smoothstep(0.05, 0.18, abs(q_uv.x - zig));
		out_rgb = mix(COLOR.rgb, vec3(1.0, 0.62, 0.18), crack * 0.7);
		out_a = COLOR.a * fade_norm * crack;
	}

	if (out_a < 0.02) {
		discard;
	}

	vec2 fow_uv = clamp(v_world_xz / max(vec2(1.0), map_world_size_m), vec2(0.0), vec2(1.0));
	float vis = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
	float fow_shade = ignore_fow_dim ? 1.0 : mix(0.24, 1.0, smoothstep(0.15, 0.85, vis));

	ALBEDO = out_rgb * fow_shade;
	ALPHA = out_a;
}
