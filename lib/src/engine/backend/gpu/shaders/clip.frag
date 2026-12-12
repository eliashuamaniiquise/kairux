// Kairux GPU transformed-clip fragment shader (Phase 05C).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag clip.frag -o clip.frag.spv
// Color writes are masked off in the clip-writer
// pipelines; this output exists only to satisfy the
// pipeline's fragment stage.
#version 450
layout(location = 0) out vec4 out_color;
void main() {
    out_color = vec4(0.0);
}
