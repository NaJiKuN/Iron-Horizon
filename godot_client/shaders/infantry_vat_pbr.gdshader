shader_type spatial;
render_mode blend_mix, depth_draw_opaque, cull_back, diffuse_burley, specular_schlick_ggx;

// IRON HORIZON: Infantry RGBA16F VAT PBR Shader (Vulkan Mobile)
// 4 Clips: 0=Idle, 1=Sprint, 2=Fire, 3=KneelProne
// UV.x stores exact vertex index for texelFetch; LOD1 skips normal VAT fetch to halve bandwidth.
// INSTANCE_CUSTOM: R = clip_id + phase_frac, G = Emissive, B = StealthAlpha, A = Shield/EMP

uniform sampler2D vat_pos_tex : filter_nearest, repeat_disable;
uniform sampler2D vat_nrm_tex : filter_nearest, repeat_disable;
uniform int frames_per_clip = 8;
uniform int lod_level = 0;

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size = vec2(384.0, 384.0);

varying vec3 v_world_pos;
varying vec4 v_team_color;
varying vec4 v_custom;

void vertex() {
    v_team_color = COLOR;
    v_custom = INSTANCE_CUSTOM;

    int clip_idx = clamp(int(floor(INSTANCE_CUSTOM.r)), 0, 3);
    float phase = fract(INSTANCE_CUSTOM.r);
    float f_scaled = phase * float(frames_per_clip);
    int f0 = int(floor(f_scaled)) % frames_per_clip;
    int f1 = (f0 + 1) % frames_per_clip;
    float f_lerp = fract(f_scaled);

    int vid = int(round(UV.x));
    int row0 = clip_idx * frames_per_clip + f0;
    int row1 = clip_idx * frames_per_clip + f1;

    vec3 dp0 = texelFetch(vat_pos_tex, ivec2(vid, row0), 0).xyz;
    vec3 dp1 = texelFetch(vat_pos_tex, ivec2(vid, row1), 0).xyz;
    VERTEX += mix(dp0, dp1, f_lerp);

    // LOD1 skips VAT normal texture fetch to halve vertex texture bandwidth on mobile GPUs
    if (lod_level == 0) {
        vec3 n0 = texelFetch(vat_nrm_tex, ivec2(vid, row0), 0).xyz;
        vec3 n1 = texelFetch(vat_nrm_tex, ivec2(vid, row1), 0).xyz;
        NORMAL = normalize(mix(n0, n1, f_lerp));
    }

    v_world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
    vec2 fow_uv = clamp(v_world_pos.xz / max(map_world_size, vec2(1.0)), vec2(0.0), vec2(1.0));
    float fow_val = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
    float fow_shade = mix(0.25, 1.0, smoothstep(0.15, 0.92, fow_val));

    vec3 uniform_col = mix(vec3(0.22, 0.25, 0.27), v_team_color.rgb, 0.62);
    ALBEDO = uniform_col * fow_shade;
    METALLIC = 0.20;
    ROUGHNESS = 0.65;
    if (v_custom.a > 0.5) {
        EMISSION = vec3(0.10, 0.28, 0.45) * fow_shade;
    }
    ALPHA = clamp(v_custom.b, 0.25, 1.0);
}
