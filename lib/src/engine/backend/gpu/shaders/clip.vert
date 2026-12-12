// Kairux GPU transformed-clip vertex shader (Phase 05C).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=vert clip.vert -o clip.vert.spv
// Vertex layout (2 floats, stride 8): NDC position only.
// Clip-writer pipelines write no color; they only update
// the stencil attachment (increment/decrement).
#version 450
layout(location = 0) in vec2 in_ndc;
void main() {
    gl_Position = vec4(in_ndc, 0.0, 1.0);
}
