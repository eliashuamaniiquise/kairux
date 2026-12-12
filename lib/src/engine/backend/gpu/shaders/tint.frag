// Kairux GPU shadow tint composite (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag tint.frag -o tint.frag.spv
// Samples a blurred coverage surface (alpha channel) and
// emits the premultiplied shadow color scaled by that
// coverage (the CPU `tint.scaled(factor)` step). The
// pipeline blends ONE / ONE_MINUS_SRC_ALPHA, so callers
// composite it over (DrawShadow command) or under (drop
// shadow filter) existing content.
#version 450
layout(set = 0, binding = 0) uniform sampler2D cov_tex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_logical;
layout(location = 2) in vec4 v_params0;
layout(location = 3) in vec4 v_params1;
layout(location = 4) in vec4 v_tint;
layout(location = 0) out vec4 out_color;
void main() {
    float cov = texture(cov_tex, v_uv).a;
    out_color = vec4(v_tint.rgb * cov, v_tint.a * cov);
}
