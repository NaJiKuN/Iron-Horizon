shader_type spatial;
render_mode blend_mix, depth_draw_opaque, cull_back, diffuse_burley, specular_schlick_ggx;

// IRON HORIZON: 4-Biome PBR Terrain Splatmap + Double-Buffered 60 FPS Fog of War
// Vertex COLOR encodes 4-biome weights: R=Steppe/Grass, G=Sand/Wadi, B=Cliff/Rock, A=Concrete/Road

uniform sampler2D fow_prev : filter_linear, repeat_disable;
uniform sampler2D fow_curr : filter_linear, repeat_disable;
uniform float fow_lerp : hint_range(0.0, 1.0) = 1.0;
uniform vec2 map_world_size = vec2(384.0, 384.0);

varying vec3 v_world_pos;
varying vec4 v_splat;

void vertex() {
    v_world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
    v_splat = COLOR;
}

float micro_grid(vec2 p) {
    vec2 g = sin(p * 1.45) * cos(p.yx * 1.15);
    return (g.x * g.y) * 0.5 + 0.5;
}

void fragment() {
    vec2 fow_uv = clamp(v_world_pos.xz / max(map_world_size, vec2(1.0)), vec2(0.0), vec2(1.0));
    float fow_p = texture(fow_prev, fow_uv).r;
    float fow_c = texture(fow_curr, fow_uv).r;
    float fow_val = mix(fow_p, fow_c, fow_lerp);

    // Smooth bilinear transitions: 0.0=Shroud, 0.5=Explored, 1.0=Live Visual
    float shroud_to_explored = smoothstep(0.08, 0.52, fow_val);
    float explored_to_visual = smoothstep(0.56, 0.94, fow_val);
    float fow_light = mix(0.08, mix(0.44, 1.0, explored_to_visual), shroud_to_explored);

    float detail = micro_grid(v_world_pos.xz * 0.65);
    vec3 col_steppe = mix(vec3(0.24, 0.31, 0.20), vec3(0.30, 0.37, 0.24), detail);
    vec3 col_sand   = mix(vec3(0.56, 0.48, 0.34), vec3(0.64, 0.55, 0.39), detail);
    vec3 col_rock   = mix(vec3(0.28, 0.29, 0.31), vec3(0.38, 0.39, 0.41), detail);
    vec3 col_urban  = mix(vec3(0.33, 0.35, 0.38), vec3(0.41, 0.43, 0.46), detail);

    float w_sum = max(v_splat.r + v_splat.g + v_splat.b + v_splat.a, 0.001);
    vec4 w = v_splat / w_sum;
    vec3 terrain_col = col_steppe * w.r + col_sand * w.g + col_rock * w.b + col_urban * w.a;

    // Subtle 3.0m tactical tile grid cue on urban pads
    vec2 tile_frac = abs(fract(v_world_pos.xz / 3.0) - 0.5);
    float grid_line = smoothstep(0.46, 0.50, max(tile_frac.x, tile_frac.y)) * w.a * 0.14;
    terrain_col -= vec3(grid_line);

    ALBEDO = terrain_col * fow_light;
    METALLIC = 0.04 + w.a * 0.08;
    ROUGHNESS = clamp(0.88 - w.a * 0.18 - detail * 0.08, 0.45, 0.95);
}
