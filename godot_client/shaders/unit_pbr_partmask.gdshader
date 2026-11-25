shader_type spatial;
render_mode blend_mix, depth_draw_opaque, cull_back, diffuse_burley, specular_schlick_ggx;

// IRON HORIZON: Unit & Structure PBR Vertex PartMask Shader (Vulkan Mobile)
// UV2.x = PartMask (0.00 Hull, 0.25 Tread, 0.50 SpinRadar/Rotor, 0.75 Barrel, 1.00 EmissiveCore)
// UV2.y = Normalized local pivot Y in [0..1] -> [-2.0m .. +4.0m]
// COLOR = MultiMesh team color (RGB = Okabe-Ito TeamColor, A = HP ratio)
// INSTANCE_CUSTOM:
//   R = Spin phase (0 on FrozenGhost/Blackout/EMP) OR Build Y-Clip progress [0.15..1.0]
//   G = Emissive multiplier (1.0 Normal, 0.5 LowPowerDim, 0.05 TotalBlackout/EMP)
//   B = Stealth/Ghost alpha OR Barrel Droop flag (< -0.5 triggers strict -15 deg droop!)
//   A = EMP / Blackout flag (> 0.5 = disabled)

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size = vec2(384.0, 384.0);
uniform float metallic_base : hint_range(0.0, 1.0) = 0.58;
uniform float roughness_base : hint_range(0.0, 1.0) = 0.42;

varying vec3 v_world_pos;
varying float v_local_y;
varying vec4 v_team_color;
varying vec4 v_custom;
varying float v_part_id;

void vertex() {
    v_team_color = COLOR;
    v_custom = INSTANCE_CUSTOM;
    v_part_id = UV2.x;

    vec3 pos = VERTEX;
    vec3 nrm = NORMAL;
    float pivot_y = UV2.y * 6.0 - 2.0;

    // Continuous GPU spin on radars, turbines & rotors (strictly halted when custom.r == 0.0)
    if (v_part_id > 0.40 && v_part_id < 0.62) {
        float angle = INSTANCE_CUSTOM.r * 6.2831853;
        float ca = cos(angle);
        float sa = sin(angle);
        vec2 rotated = vec2(pos.x * ca - pos.z * sa, pos.x * sa + pos.z * ca);
        pos.x = rotated.x;
        pos.z = rotated.y;
        vec2 rn = vec2(nrm.x * ca - nrm.z * sa, nrm.x * sa + nrm.z * ca);
        nrm.x = rn.x;
        nrm.z = rn.y;
    }

    // -15 degree Barrel Droop strictly on Total Blackout or EMP (custom.b < -0.5)
    // Partial Low Power dims emissive 50% (custom.g = 0.5) WITHOUT triggering barrel droop.
    if (v_part_id > 0.65 && v_part_id < 0.88 && INSTANCE_CUSTOM.b < -0.5) {
        float droop_rad = 0.26179939; // 15 degrees downward pitch around local X axis
        float cd = cos(droop_rad);
        float sd = sin(droop_rad);
        vec3 rel = pos - vec3(0.0, pivot_y, 0.25);
        float ny = rel.y * cd - rel.z * sd;
        float nz = rel.y * sd + rel.z * cd;
        pos.y = pivot_y + ny;
        pos.z = 0.25 + nz;
        float nny = nrm.y * cd - nrm.z * sd;
        float nnz = nrm.y * sd + nrm.z * cd;
        nrm.y = nny;
        nrm.z = nnz;
    }

    VERTEX = pos;
    NORMAL = normalize(nrm);
    v_local_y = pos.y;
    v_world_pos = (MODEL_MATRIX * vec4(pos, 1.0)).xyz;
}

void fragment() {
    // Place-First Auto-Scaffold / MCR Y-Clip sweep when building progress < 0.999
    if (v_custom.r > 0.05 && v_custom.r < 0.995 && v_custom.b >= 0.0) {
        float clip_height = v_custom.r * 4.5;
        if (v_local_y > clip_height) {
            discard;
        }
    }

    vec2 fow_uv = clamp(v_world_pos.xz / max(map_world_size, vec2(1.0)), vec2(0.0), vec2(1.0));
    float fow_p = texture(fow_prev, fow_uv).r;
    float fow_c = texture(fow_curr, fow_uv).r;
    float fow_val = mix(fow_p, fow_c, fow_lerp);
    float fow_shade = mix(0.28, 1.0, smoothstep(0.15, 0.92, fow_val));

    // Base metallic armor + team trim + damage darkening (<50% / <25% HP)
    vec3 armor_steel = vec3(0.26, 0.29, 0.33);
    vec3 tread_dark = vec3(0.10, 0.11, 0.12);
    vec3 base_col = mix(armor_steel, v_team_color.rgb, 0.52);

    if (v_part_id > 0.15 && v_part_id < 0.38) {
        base_col = tread_dark;
    }

    float hp_ratio = v_team_color.a;
    float dmg_darken = mix(0.55, 1.0, smoothstep(0.20, 0.65, hp_ratio));
    base_col *= dmg_darken * fow_shade;

    // EMP cyan-blue static tint when disabled
    float emp_flag = step(0.5, v_custom.a);
    base_col = mix(base_col, vec3(0.18, 0.36, 0.55) * fow_shade, emp_flag * 0.35);

    ALBEDO = base_col;
    METALLIC = (v_part_id > 0.15 && v_part_id < 0.38) ? 0.25 : metallic_base;
    ROUGHNESS = (v_part_id > 0.15 && v_part_id < 0.38) ? 0.78 : roughness_base;

    // Emissive core / optics (dims 50% on Low Power, drops to ~5% on Total Blackout/EMP)
    if (v_part_id > 0.90) {
        EMISSION = v_team_color.rgb * (1.8 * v_custom.g * fow_shade);
    } else if (emp_flag > 0.5) {
        EMISSION = vec3(0.08, 0.22, 0.38) * fow_shade;
    }

    float alpha_val = (v_custom.b >= 0.0) ? clamp(v_custom.b, 0.25, 1.0) : 1.0;
    ALPHA = alpha_val;
}
