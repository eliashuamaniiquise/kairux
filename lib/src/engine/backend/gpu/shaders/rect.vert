// Kairux GPU rect vertex shader (Phase 05A).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=vert rect.vert -o rect.vert.spv
// Per-rect data travels as vertex attributes (see pipeline.rs
// for the layout and the push-constant environment note).
#version 450
layout(location = 0) in vec2 in_ndc;
layout(location = 1) in vec2 in_logical;
layout(location = 2) in vec2 in_rect_min;
layout(location = 3) in vec2 in_rect_size;
layout(location = 4) in float in_radius;
layout(location = 5) in vec4 in_top;
layout(location = 6) in vec4 in_bottom;
layout(location = 0) out vec2 v_logical;
layout(location = 1) out vec2 v_rect_min;
layout(location = 2) out vec2 v_rect_size;
layout(location = 3) out float v_radius;
layout(location = 4) out vec4 v_top;
layout(location = 5) out vec4 v_bottom;
void main() {
    gl_Position = vec4(in_ndc, 0.0, 1.0);
    v_logical = in_logical;
    v_rect_min = in_rect_min;
    v_rect_size = in_rect_size;
    v_radius = in_radius;
    v_top = in_top;
    v_bottom = in_bottom;
}
