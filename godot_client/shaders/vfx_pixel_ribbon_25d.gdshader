shader_type spatial;
render_mode unshaded, cull_disabled, blend_add, depth_draw_never;

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size_m = vec2(192.0, 192.0);

varying flat highp vec4 v_custom;
varying highp vec2 v_world_xz;

void vertex() {
	// Strictly 11-bit [0..2047] FP16-safe INSTANCE_CUSTOM packing:
	// R: ribbon_kind (0=Tracer, 1=SmokeTrail, 2=CiwsStream, 3=HelionBeam, 4=ArcRailLightning, 5=EmpShockwaveRing, 6=SolarisSkyBeam, 7=EclipseFissure)
	// G: phase_or_progress_u11 (0..2047)
	// B: intensity_u11 (0..2047; 511 = 1.0x)
	// A: flags_u11 (bit 0: ignore_fow_dim)
	v_custom = INSTANCE_CUSTOM;
	vec3 world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	v_world_xz = world_pos.xz;
}

void fragment() {
	int kind = int(round(clamp(v_custom.r, 0.0, 2047.0)));
	highp float phase = clamp(v_custom.g / 2047.0, 0.0, 1.0);
	highp float intensity = clamp(v_custom.b / 511.0, 0.0, 4.0);
	uint a_u11 = uint(round(clamp(v_custom.a, 0.0, 2047.0)));
	bool ignore_fow_dim = (a_u11 & 1u) != 0u;

	vec2 q_uv = (floor(UV * vec2(16.0, 32.0)) + 0.5) / vec2(16.0, 32.0);
	float cross_dist = abs(q_uv.x - 0.5) * 2.0;
	float core_mask = 0.0;
	vec3 out_rgb = COLOR.rgb;

	if (kind == 0 || kind == 2) {
		// Tracer / CIWS stream: crisp quantized bright needle along length
		float dash = (kind == 2) ? step(0.28, fract(q_uv.y * 5.0 + phase * 3.0)) : 1.0;
		float taper = 1.0 - smoothstep(0.25, 0.95, cross_dist);
		float head = smoothstep(0.0, 0.45, q_uv.y);
		core_mask = taper * dash * head;
		out_rgb = mix(COLOR.rgb, vec3(1.0, 0.98, 0.88), step(0.65, core_mask));
	} else if (kind == 1) {
		// ATGM / SAM / Artillery pixel smoke ribbon
		float checker = mod(floor(UV.x * 12.0) + floor(UV.y * 28.0), 2.0);
		float body = 1.0 - smoothstep(0.2, 0.9, cross_dist);
		core_mask = body * mix(0.45, 0.85, checker) * (1.0 - q_uv.y * 0.45);
	} else if (kind == 3 || kind == 6) {
		// Cascading Helion Beam (3) or Solaris Orbital Sky-Beam (6)
		float core_w = (kind == 6) ? 0.45 : 0.32;
		float outer = 1.0 - smoothstep(core_w, 0.98, cross_dist);
		float inner = 1.0 - smoothstep(0.0, core_w, cross_dist);
		float pulse = 0.85 + 0.15 * sin(q_uv.y * 24.0 + phase * 18.0);
		core_mask = outer * pulse;
		out_rgb = mix(COLOR.rgb, vec3(0.92, 0.99, 1.0), inner);
	} else if (kind == 4) {
		// Chained Arc-Rail Lightning jagged pixel bolt
		float zig = 0.5 + 0.28 * sin(q_uv.y * 18.84 + phase * 31.4);
		float d_bolt = abs(q_uv.x - zig) * 2.4;
		core_mask = 1.0 - smoothstep(0.08, 0.52, d_bolt);
		out_rgb = mix(COLOR.rgb, vec3(0.95, 0.98, 1.0), step(0.6, core_mask));
	} else if (kind == 5) {
		// EMP Shockwave / Orbital Ring expanding pixel circle
		vec2 p = (floor(UV * 32.0) + 0.5) / 16.0 - 1.0;
		float r = length(p);
		float ring_r = mix(0.18, 0.92, phase);
		float ring = 1.0 - smoothstep(0.04, 0.16, abs(r - ring_r));
		core_mask = ring * (1.0 - phase * 0.6);
		out_rgb = mix(COLOR.rgb, vec3(0.9, 0.98, 1.0), step(0.7, ring));
	} else {
		// Eclipse Ground Fissure / Seismic glow line
		float crack = 0.5 + 0.18 * cos(q_uv.y * 14.0 + phase * 6.0);
		float d_crack = abs(q_uv.x - crack) * 2.2;
		core_mask = (1.0 - smoothstep(0.10, 0.55, d_crack)) * (1.0 - q_uv.y * 0.2);
	}

	float out_a = clamp(core_mask * COLOR.a, 0.0, 1.0);
	if (out_a < 0.02) {
		discard;
	}

	vec2 fow_uv = clamp(v_world_xz / max(vec2(1.0), map_world_size_m), vec2(0.0), vec2(1.0));
	float vis = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
	float fow_shade = ignore_fow_dim ? 1.0 : mix(0.30, 1.0, smoothstep(0.15, 0.85, vis));

	ALBEDO = out_rgb * intensity * fow_shade;
	ALPHA = out_a;
}
