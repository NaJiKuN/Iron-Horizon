shader_type spatial;
render_mode unshaded, cull_disabled, blend_mix, depth_draw_never;

varying flat highp vec4 v_custom;

void vertex() {
	v_custom = INSTANCE_CUSTOM;
}

void fragment() {
	// `v_custom` channels strictly in `11`-bit `[0..2047]` (`FP16`-safe on `GLES3`):
	// `r`: `0 = SelectionRing + HP/Veterancy`, `1 = WaypointRibbon`, `2 = RallyRibbon`, `3 = FadingConfirmationLine`, `4 = FormationMarker`
	// `g`: `hp_ratio_u11` (`0..2047`) or `fade_u11` (`0..2047`)
	// `b`: `veterancy_rank` (`0..3`) or `order_kind`
	int kind = int(round(clamp(v_custom.r, 0.0, 2047.0)));
	float g_norm = clamp(v_custom.g / 2047.0, 0.0, 1.0);
	int meta_b = int(round(clamp(v_custom.b, 0.0, 2047.0)));

	vec3 out_rgb = COLOR.rgb;
	float out_a = 0.0;

	if (kind == 0) {
		// Selection Ring + top Health/Veterancy arc/bar
		vec2 p = UV * 2.0 - 1.0;
		float dist = length(p);
		if (dist >= 0.80 && dist <= 0.96) {
			out_a = COLOR.a;
		}
		// Compact pixel-crisp HP bar along upper edge (`UV.y in [0.02..0.11]`) when damaged or Veteran:
		if (UV.y >= 0.02 && UV.y <= 0.11 && UV.x >= 0.15 && UV.x <= 0.85) {
			float bar_u = (UV.x - 0.15) / 0.70;
			out_rgb = (bar_u <= g_norm)
				? mix(vec3(0.95, 0.22, 0.16), vec3(0.20, 0.96, 0.46), g_norm)
				: vec3(0.08, 0.10, 0.14);
			out_a = 0.92;
		}
		// Veterancy rank pips (`1..3` gold chevrons above right corner):
		if (meta_b > 0 && UV.y >= 0.13 && UV.y <= 0.20) {
			int pip_slot = int(floor((UV.x - 0.62) / 0.08));
			if (pip_slot >= 0 && pip_slot < meta_b) {
				out_rgb = vec3(1.0, 0.84, 0.22);
				out_a = 0.95;
			}
		}
	} else if (kind == 1 || kind == 2 || kind == 3) {
		// Waypoint / Rally / 1.0s Fading Command Confirmation dashed tactical ribbon:
		float edge = 1.0 - smoothstep(0.32, 0.50, abs(UV.x - 0.5));
		float dash = (kind == 2) ? step(0.35, fract(UV.y * 6.0)) : 1.0;
		float fade = (kind == 3) ? g_norm : 1.0;
		out_a = COLOR.a * edge * dash * fade;
	} else {
		// DrawFormation slot preview chevron disc:
		vec2 p = UV * 2.0 - 1.0;
		float d = length(p);
		if (d <= 0.85 && d >= 0.52) {
			out_a = COLOR.a * g_norm;
		}
	}

	if (out_a < 0.02) {
		discard;
	}

	ALBEDO = out_rgb;
	ALPHA = out_a;
}
