// Kairux GPU vector-path blend vertex shader (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=vert vector_blend.vert -o vector_blend.vert.spv
// The vector vertex layout (56 floats) plus two tail
// attributes at stride 244: location 19 blend mode index,
// location 20 (frame background rgb, opaque-destination
// flag). Used only for non-SourceOver path paints, which
// composite through the snapshot/input-attachment path.
#version 450
layout(location = 0) in vec2 in_ndc;
layout(location = 1) in vec2 in_logical;
layout(location = 2) in vec2 in_uv;
layout(location = 3) in vec2 in_grad_from;
layout(location = 4) in vec2 in_grad_to;
layout(location = 5) in vec2 in_grad_center;
layout(location = 6) in float in_grad_radius;
layout(location = 7) in float in_grad_kind;
layout(location = 8) in vec4 in_stops[8];
layout(location = 16) in vec4 in_stop_pos0;
layout(location = 17) in vec4 in_stop_pos1;
layout(location = 18) in float in_stop_count;
layout(location = 19) in float in_blend_mode;
layout(location = 20) in vec4 in_opaque_bg;
layout(location = 0) out vec2 v_logical;
layout(location = 1) out vec2 v_uv;
layout(location = 2) out vec2 v_grad_from;
layout(location = 3) out vec2 v_grad_to;
layout(location = 4) out vec2 v_grad_center;
layout(location = 5) out float v_grad_radius;
layout(location = 6) out float v_grad_kind;
layout(location = 7) out vec4 v_stops[8];
layout(location = 15) out vec4 v_stop_pos0;
layout(location = 16) out vec4 v_stop_pos1;
layout(location = 17) out float v_stop_count;
layout(location = 18) out float v_blend_mode;
layout(location = 19) out vec4 v_opaque_bg;
void main() {
    gl_Position = vec4(in_ndc, 0.0, 1.0);
    v_logical = in_logical;
    v_uv = in_uv;
    v_grad_from = in_grad_from;
    v_grad_to = in_grad_to;
    v_grad_center = in_grad_center;
    v_grad_radius = in_grad_radius;
    v_grad_kind = in_grad_kind;
    v_stops = in_stops;
    v_stop_pos0 = in_stop_pos0;
    v_stop_pos1 = in_stop_pos1;
    v_stop_count = in_stop_count;
    v_blend_mode = in_blend_mode;
    v_opaque_bg = in_opaque_bg;
}
