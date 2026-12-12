// Kairux GPU rect vertex shader (Phase 05B).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=vert rect.vert -o rect.vert.spv
// Vertex layout (66 floats, stride 264) — see pipeline.rs
// and GpuBackend::append_rect for the packing contract.
#version 450
layout(location = 0) in vec2 in_ndc;
layout(location = 1) in vec2 in_logical;
layout(location = 2) in vec2 in_rect_min;
layout(location = 3) in vec2 in_rect_size;
layout(location = 4) in float in_radius;
layout(location = 5) in vec4 in_top;
layout(location = 6) in vec4 in_bottom;
layout(location = 7) in vec2 in_grad_from;
layout(location = 8) in vec2 in_grad_to;
layout(location = 9) in vec2 in_grad_center;
layout(location = 10) in float in_grad_radius;
layout(location = 11) in float in_grad_kind;
layout(location = 12) in vec4 in_stops[8];
layout(location = 20) in vec4 in_stop_pos0;
layout(location = 21) in vec4 in_stop_pos1;
layout(location = 22) in float in_stop_count;
layout(location = 0) out vec2 v_logical;
layout(location = 1) out vec2 v_rect_min;
layout(location = 2) out vec2 v_rect_size;
layout(location = 3) out float v_radius;
layout(location = 4) out vec4 v_top;
layout(location = 5) out vec4 v_bottom;
layout(location = 6) out vec2 v_grad_from;
layout(location = 7) out vec2 v_grad_to;
layout(location = 8) out vec2 v_grad_center;
layout(location = 9) out float v_grad_radius;
layout(location = 10) out float v_grad_kind;
layout(location = 11) out vec4 v_stops[8];
layout(location = 19) out vec4 v_stop_pos0;
layout(location = 20) out vec4 v_stop_pos1;
layout(location = 21) out float v_stop_count;
void main() {
    gl_Position = vec4(in_ndc, 0.0, 1.0);
    v_logical = in_logical;
    v_rect_min = in_rect_min;
    v_rect_size = in_rect_size;
    v_radius = in_radius;
    v_top = in_top;
    v_bottom = in_bottom;
    v_grad_from = in_grad_from;
    v_grad_to = in_grad_to;
    v_grad_center = in_grad_center;
    v_grad_radius = in_grad_radius;
    v_grad_kind = in_grad_kind;
    v_stops = in_stops;
    v_stop_pos0 = in_stop_pos0;
    v_stop_pos1 = in_stop_pos1;
    v_stop_count = in_stop_count;
}
