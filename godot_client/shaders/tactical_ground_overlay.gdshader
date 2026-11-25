shader_type spatial;
render_mode blend_mix, depth_draw_never, cull_disabled, unshaded;

// IRON HORIZON: Instanced MultiMesh Tactical Ground Overlay Shader (Zero ImmediateMesh!)
// INSTANCE_CUSTOM.r selects overlay mode:
//   0 = Selection Ring, 1 = Health/Veterancy Bar, 2 = DrawFormation Slot Marker,
//   3 = Build Footprint / Radius Grid, 4 = Strategic Zoom NATO Icon

varying vec4 v_color;
varying vec4 v_custom;

void vertex() {
    v_color = COLOR;
    v_custom = INSTANCE_CUSTOM;
}

void fragment() {
    vec2 centered = UV - vec2(0.5);
    float dist = length(centered);
    float mode = v_custom.r;
    float alpha_out = 0.0;
    vec3 col_out = v_color.rgb;

    if (mode < 0.5) {
        // Mode 0: Crisp Selection Ring
        float outer = smoothstep(0.49, 0.46, dist);
        float inner = smoothstep(0.36, 0.39, dist);
        alpha_out = outer * inner * v_color.a;
    } else if (mode < 1.5) {
        // Mode 1: Health Bar + Veterancy Rank chevrons
        float hp_frac = clamp(v_custom.g, 0.0, 1.0);
        float fill = step(UV.x, hp_frac);
        col_out = mix(vec3(0.08, 0.09, 0.10), v_color.rgb, fill);
        alpha_out = v_color.a;
    } else if (mode < 2.5) {
        // Mode 2: DrawFormation Slot Diamond Marker
        float manhattan = abs(centered.x) + abs(centered.y);
        float outer = smoothstep(0.46, 0.42, manhattan);
        float inner = smoothstep(0.24, 0.28, manhattan);
        alpha_out = outer * inner * v_color.a;
    } else if (mode < 3.5) {
        // Mode 3: Projected Build Footprint Grid (Green/Red)
        vec2 grid = abs(fract(UV * 3.0) - 0.5);
        float line = smoothstep(0.42, 0.48, max(grid.x, grid.y));
        alpha_out = mix(0.24, 0.78, line) * v_color.a;
    } else {
        // Mode 4: Strategic Zoom NATO Framed Icon
        float border = step(0.40, max(abs(centered.x), abs(centered.y)));
        float cross_diag = smoothstep(0.09, 0.04, abs(centered.x - centered.y)) +
                           smoothstep(0.09, 0.04, abs(centered.x + centered.y));
        alpha_out = clamp(border + cross_diag * 0.55 + 0.22, 0.0, 1.0) * v_color.a;
    }

    if (alpha_out < 0.02) {
        discard;
    }
    ALBEDO = col_out;
    ALPHA = alpha_out;
}
