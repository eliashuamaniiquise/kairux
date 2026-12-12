// Kairux GPU image vertex shader (Phase 05B).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=vert image.vert -o image.vert.spv
// Vertex layout (14 floats, stride 56) — see pipeline.rs.
#version 450
layout(location = 0) in vec2 in_ndc;
layout(location = 1) in vec2 in_logical;
layout(location = 2) in vec2 in_rect_min;
layout(location = 3) in vec2 in_rect_size;
layout(location = 4) in float in_radius;
layout(location = 5) in vec2 in_uv;
layout(location = 6) in float in_opacity;
layout(location = 0) out vec2 v_logical;
layout(location = 1) out vec2 v_rect_min;
layout(location = 2) out vec2 v_rect_size;
layout(location = 3) out float v_radius;
layout(location = 4) out vec2 v_uv;
layout(location = 5) out float v_opacity;
void main() {
    gl_Position = vec4(in_ndc, 0.0, 1.0);
    v_logical = in_logical;
    v_rect_min = in_rect_min;
    v_rect_size = in_rect_size;
    v_radius = in_radius;
    v_uv = in_uv;
    v_opacity = in_opacity;
}
