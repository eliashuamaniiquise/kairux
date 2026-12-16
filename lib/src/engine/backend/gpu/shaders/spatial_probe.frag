#version 450
// KGA.2 execution-probe fragment shader: writes the flat
// push-constant color carried by the vertex stage.
layout(location = 0) in vec4 in_color;
layout(location = 0) out vec4 out_color;
void main() {
    out_color = in_color;
}
