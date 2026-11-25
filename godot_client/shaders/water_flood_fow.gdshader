shader_type spatial;
render_mode blend_mix, depth_draw_opaque, cull_back, diffuse_burley, specular_schlick_ggx;

// IRON HORIZON: Animated Water & Dynamic Rising Flood Basin Shader + Double-Buffered 60 FPS FoW

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size = vec2(384.0, 384.0);
uniform float flood_wave_progress : hint_range(0.0, 1.0) = 0.0;

varying vec3 v_world_pos;

void vertex() {
    vec3 wp = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
    float wave = sin(wp.x * 0.35 + TIME * 1.8) * cos(wp.z * 0.32 - TIME * 1.4) * 0.06;
    VERTEX.y += wave * (1.0 + flood_wave_progress * 1.5);
    v_world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
    vec2 fow_uv = clamp(v_world_pos.xz / max(map_world_size, vec2(1.0)), vec2(0.0), vec2(1.0));
    float fow_val = mix(texture(fow_prev, fow_uv).r, texture(fow_curr, fow_uv).r, fow_lerp);
    float fow_light = mix(0.10, mix(0.45, 1.0, smoothstep(0.55, 0.94, fow_val)), smoothstep(0.08, 0.52, fow_val));

    float ripple = sin(v_world_pos.x * 1.2 + TIME * 2.2) * cos(v_world_pos.z * 1.1 - TIME * 1.9);
    vec3 deep_water = vec3(0.06, 0.19, 0.29);
    vec3 flood_foam = vec3(0.24, 0.42, 0.50);
    vec3 water_col = mix(deep_water, flood_foam, clamp(ripple * 0.25 + 0.25 + flood_wave_progress * 0.35, 0.0, 1.0));

    ALBEDO = water_col * fow_light;
    METALLIC = 0.12;
    ROUGHNESS = 0.18;
    ALPHA = 0.86;
}
