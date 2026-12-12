// Kairux GPU effect-quad vertex shader (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=vert quad.vert -o quad.vert.spv
// Vertex layout (18 floats, stride 72): ndc, uv,
// logical, params0, params1, tint. Shared by the blur,
// composite, blend, tint, shadow-extract, mask-raster and
// analytic-shadow pipelines (each declares all six
// attributes; parameters are interpreted per shader).
#version 450
layout(location = 0) in vec2 in_ndc;
layout(location = 1) in vec2 in_uv;
layout(location = 2) in vec2 in_logical;
layout(location = 3) in vec4 in_params0;
layout(location = 4) in vec4 in_params1;
layout(location = 5) in vec4 in_tint;
layout(location = 0) out vec2 v_uv;
layout(location = 1) out vec2 v_logical;
layout(location = 2) out vec4 v_params0;
layout(location = 3) out vec4 v_params1;
layout(location = 4) out vec4 v_tint;
void main() {
    gl_Position = vec4(in_ndc, 0.0, 1.0);
    v_uv = in_uv;
    v_logical = in_logical;
    v_params0 = in_params0;
    v_params1 = in_params1;
    v_tint = in_tint;
}
