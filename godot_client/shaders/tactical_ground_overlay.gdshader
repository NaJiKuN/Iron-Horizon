shader_type spatial;
render_mode unshaded, cull_disabled, blend_mix, depth_draw_never;

varying flat highp vec4 v_custom;

void vertex() {
	v_custom = INSTANCE_CUSTOM;
}

void fragment() {
	// `v_custom` channels strictly in `11`-bit `[0..2047]` (`FP16`-safe on `GLES3`):
	// `r`: `0 = SelectionRing`, `1 = WaypointRibbon`, `2 = RallyRibbon`, `3 = FadingConfirmationLine`, `4 = FormationMarker`, `5 = Health/Veterancy Billboard`
	// `g`: `hp_ratio_u11` (`0..2047`) or `fade_u11` (`0..2047`)
	// `b`: `veterancy_rank` (`0..3`) or `order_kind`
	int kind = int(round(clamp(v_custom.r, 0.0, 2047.0)));
	highp float g_norm = clamp(v_custom.g / 2047.0, 0.0, 1.0);
	int meta_b = int(round(clamp(v_custom.b, 0.0, 2047.0)));
	int n_pips = clamp(meta_b, 0, 3);

	vec3 out_rgb = COLOR.rgb;
	float out_a = 0.0;

	vec2 p = UV * 2.0 - 1.0;
	float dist = length(p);
	float dist_fw = fwidth(dist);
	float uv_y_fw = fwidth(UV.y);

	if (kind == 0) {
		// Ground Selection Ring (quad rotated by camera azimuth) + fallback top HP/Veterancy bar
		float ring_thick = clamp(max(0.095, dist_fw * 2.2), 0.095, 0.14);
		if (dist >= 0.68 && dist <= (0.68 + ring_thick)) {
			out_a = COLOR.a;
		}
		// Screen-pixel-stabilized horizontal HP bar strictly above the selection ring (`dist > 0.82`),
		// rendered ONLY when damaged (`g_norm < 0.999`; `SPEC.md` §3.2):
		float bar_h = clamp(max(0.06, uv_y_fw * 2.8), 0.06, 0.125);
		float g_x0 = (n_pips > 0) ? 0.14 : 0.18;
		float g_x1 = (n_pips > 0) ? 0.68 : 0.78;
		if (g_norm < 0.999 && UV.y >= 0.015 && UV.y <= (0.015 + bar_h) && UV.x >= g_x0 && UV.x <= g_x1) {
			float bar_u = (UV.x - g_x0) / (g_x1 - g_x0);
			out_rgb = (bar_u <= g_norm)
				? mix(vec3(0.95, 0.22, 0.16), vec3(0.20, 0.96, 0.46), g_norm)
				: vec3(0.08, 0.10, 0.14);
			out_a = 0.94;
		}
		// Veterancy rank pips (`1..3` dark-bordered gold chevrons):
		if (n_pips > 0) {
			float gp_pitch = 0.085;
			float gp_start = (g_norm < 0.999) ? 0.72 : (0.50 - 0.5 * float(n_pips) * gp_pitch);
			float gp_end = gp_start + float(n_pips) * gp_pitch;
			if (UV.y >= 0.025 && UV.y <= 0.115 && UV.x >= gp_start && UV.x < gp_end) {
				float pip_local = fract((UV.x - gp_start) / gp_pitch);
				if (pip_local >= 0.10 && pip_local <= 0.86) {
					if (pip_local >= 0.20 && pip_local <= 0.76 && UV.y >= 0.04 && UV.y <= 0.10) {
						out_rgb = vec3(1.0, 0.84, 0.22);
						out_a = 0.97;
					} else {
						out_rgb = vec3(0.03, 0.04, 0.06);
						out_a = 0.92;
					}
				}
			}
		}
	} else if (kind == 5) {
		// Camera-aligned floating Health & Veterancy bar (`Damaged & Selected` / `Veteran & Selected`)
		if (g_norm < 0.999) {
			float x0 = (n_pips > 0) ? 0.04 : 0.08;
			float x1 = (n_pips > 0) ? 0.66 : 0.92;
			float bx0 = x0 - 0.025;
			float bx1 = x1 + 0.025;
			if (UV.x >= bx0 && UV.x <= bx1 && UV.y >= 0.16 && UV.y <= 0.84) {
				if (UV.x >= x0 && UV.x <= x1 && UV.y >= 0.24 && UV.y <= 0.76) {
					float bar_u = (UV.x - x0) / (x1 - x0);
					out_rgb = (bar_u <= g_norm)
						? mix(vec3(0.95, 0.22, 0.16), vec3(0.20, 0.96, 0.46), g_norm)
						: vec3(0.08, 0.10, 0.14);
					out_a = 0.97;
				} else {
					out_rgb = vec3(0.03, 0.04, 0.06);
					out_a = 0.92;
				}
			}
			if (n_pips > 0) {
				float pip_pitch = 0.095;
				float pip_start = 0.71;
				float pip_end = pip_start + float(n_pips) * pip_pitch;
				if (UV.x >= pip_start && UV.x < pip_end && UV.y >= 0.14 && UV.y <= 0.86) {
					float pip_local = fract((UV.x - pip_start) / pip_pitch);
					if (pip_local <= 0.86) {
						if (pip_local >= 0.12 && pip_local <= 0.74 && UV.y >= 0.22 && UV.y <= 0.78) {
							out_rgb = vec3(1.0, 0.84, 0.22);
							out_a = 0.98;
						} else {
							out_rgb = vec3(0.03, 0.04, 0.06);
							out_a = 0.92;
						}
					}
				}
			}
		} else if (n_pips > 0) {
			// Full-HP Veteran (`g_norm >= 0.999`): NO HP bar, centered dark-bordered gold veterancy pips
			float pip_pitch = 0.12;
			float pip_start = 0.50 - 0.5 * float(n_pips) * pip_pitch;
			float pip_end = pip_start + float(n_pips) * pip_pitch;
			if (UV.x >= pip_start && UV.x < pip_end && UV.y >= 0.14 && UV.y <= 0.86) {
				float pip_local = fract((UV.x - pip_start) / pip_pitch);
				if (pip_local >= 0.08 && pip_local <= 0.92) {
					if (pip_local >= 0.18 && pip_local <= 0.82 && UV.y >= 0.22 && UV.y <= 0.78) {
						out_rgb = vec3(1.0, 0.84, 0.22);
						out_a = 0.98;
					} else {
						out_rgb = vec3(0.03, 0.04, 0.06);
						out_a = 0.92;
					}
				}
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
		if (dist <= 0.85 && dist >= 0.52) {
			out_a = COLOR.a * g_norm;
		}
	}

	if (out_a < 0.02) {
		discard;
	}

	ALBEDO = out_rgb;
	ALPHA = out_a;
}
