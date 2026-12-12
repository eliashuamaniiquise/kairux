// Kairux GPU separable Gaussian blur (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag blur.frag -o blur.frag.spv
// Fragment (not compute) implementation chosen for
// universal storage-image-free support; two passes
// (horizontal then vertical) over premultiplied channels
// with clamped-edge sampling (sampler CLAMP_TO_EDGE),
// mirroring the CPU kernel: radius ceil(3*sigma) capped
// at 192, weights exp(-x^2/(2*sigma^2)), normalized.
// params0 = (dir_x, dir_y, texel_x, texel_y)
// params1 = (sigma_physical, radius, -, -)
#version 450
layout(set = 0, binding = 0) uniform sampler2D src_tex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_logical;
layout(location = 2) in vec4 v_params0;
layout(location = 3) in vec4 v_params1;
layout(location = 4) in vec4 v_tint;
layout(location = 0) out vec4 out_color;
void main() {
    float sigma = v_params1.x;
    float radius = v_params1.y;
    vec2 dir = v_params0.xy;
    vec2 texel = v_params0.zw;
    if (sigma <= 0.0 || radius < 0.5) {
        out_color = texture(src_tex, v_uv);
        return;
    }
    vec2 step_uv = dir * texel;
    vec4 acc = texture(src_tex, v_uv);
    float wsum = 1.0;
    float denom = 2.0 * sigma * sigma;
    for (int i = 1; i <= 192; i++) {
        if (float(i) > radius) break;
        float fi = float(i);
        float w = exp(-fi * fi / denom);
        acc += w * (texture(src_tex, v_uv + step_uv * fi)
                  + texture(src_tex, v_uv - step_uv * fi));
        wsum += 2.0 * w;
    }
    out_color = acc / wsum;
}
