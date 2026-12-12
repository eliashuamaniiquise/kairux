// Kairux GPU shadow silhouette extraction (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag shadow_extract.frag -o shadow_extract.frag.spv
// Dilates the source alpha by a Chebyshev radius
// (separable max on CPU; square max here, offsets within
// the documented radius cap of 64) and shifts it by the
// shadow offset, mirroring effects::shadow::apply_drop_shadow
// stages before the blur. Output is (0,0,0,coverage) so the
// existing separable blur pipeline finishes the silhouette.
// params0 = (spread_radius_px, offset_x_px, offset_y_px, texel_x)
// params1 = (texel_y, -, -, -)
#version 450
layout(set = 0, binding = 0) uniform sampler2D src_tex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_logical;
layout(location = 2) in vec4 v_params0;
layout(location = 3) in vec4 v_params1;
layout(location = 4) in vec4 v_tint;
layout(location = 0) out vec4 out_color;
void main() {
    int radius = int(v_params0.x + 0.5);
    vec2 offset = v_params0.yz;
    vec2 texel = vec2(v_params0.w, v_params1.x);
    vec2 base = v_uv - offset * texel;
    float best = 0.0;
    for (int dy = -64; dy <= 64; dy++) {
        if (abs(dy) > radius) continue;
        for (int dx = -64; dx <= 64; dx++) {
            if (abs(dx) > radius) continue;
            best = max(best, texture(src_tex, base + texel * vec2(float(dx), float(dy))).a);
        }
    }
    out_color = vec4(0.0, 0.0, 0.0, best);
}
