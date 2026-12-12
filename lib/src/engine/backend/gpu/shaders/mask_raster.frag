// Kairux GPU raster opacity-mask (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag mask_raster.frag -o mask_raster.frag.spv
// Binding 0 = premultiplied layer texels, binding 1 = the
// path-coverage mask texture (CPU rasterizer output, the
// documented hybrid part). params0.x = density;
// params1 = (mask_origin_x_px, mask_origin_y_px,
// mask_w_px, mask_h_px) in device physical pixels.
// Outside the mask bounds the factor is 0, matching
// MaskEntry::Raster::factor_at on CPU.
#version 450
layout(set = 0, binding = 0) uniform sampler2D layer_tex;
layout(set = 0, binding = 1) uniform sampler2D mask_tex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_logical;
layout(location = 2) in vec4 v_params0;
layout(location = 3) in vec4 v_params1;
layout(location = 4) in vec4 v_tint;
layout(location = 0) out vec4 out_color;
void main() {
    vec2 phys = v_logical * v_params0.x;
    vec2 muv = (phys - v_params1.xy) / v_params1.zw;
    float factor = 0.0;
    if (all(greaterThanEqual(muv, vec2(0.0))) && all(lessThan(muv, vec2(1.0)))) {
        factor = texture(mask_tex, muv).r;
    }
    out_color = texture(layer_tex, v_uv) * factor;
}
