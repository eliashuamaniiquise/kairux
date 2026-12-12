// Kairux GPU premultiplied layer composite (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag composite.frag -o composite.frag.spv
// Samples a premultiplied layer/filter result and scales
// it by the group opacity (params0.x) exactly once. The
// pipeline blends with factors ONE / ONE_MINUS_SRC_ALPHA
// (premultiplied SourceOver, matching RgbaSurface and
// the CPU main-surface flatten for opaque sources).
#version 450
layout(set = 0, binding = 0) uniform sampler2D layer_tex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_logical;
layout(location = 2) in vec4 v_params0;
layout(location = 3) in vec4 v_params1;
layout(location = 4) in vec4 v_tint;
layout(location = 0) out vec4 out_color;
void main() {
    out_color = texture(layer_tex, v_uv) * v_params0.x;
}
