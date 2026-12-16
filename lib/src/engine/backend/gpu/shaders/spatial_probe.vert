#version 450
// KGA.2 execution-probe vertex shader (infrastructure
// validation only, not a production 3D pipeline).
// CPU side uploads a column-major Mat4 (KMF.9 layout:
// cols in order) plus one flat color as push constants.
layout(location = 0) in vec3 position;
layout(push_constant) uniform Push {
    mat4 mvp;
    vec4 color;
} pc;
layout(location = 0) out vec4 out_color;
void main() {
    gl_Position = pc.mvp * vec4(position, 1.0);
    out_color = pc.color;
}
