// Kairux GPU rect fragment shader (Phase 05A).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag rect.frag -o rect.frag.spv
#version 450
layout(location = 0) in vec2 v_logical;
layout(location = 1) in vec2 v_rect_min;
layout(location = 2) in vec2 v_rect_size;
layout(location = 3) in float v_radius;
layout(location = 4) in vec4 v_top;
layout(location = 5) in vec4 v_bottom;
layout(location = 0) out vec4 out_color;
float rounded_box_sdf(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
void main() {
    vec2 local = v_logical - v_rect_min;
    float t = v_rect_size.y > 0.0 ? clamp(local.y / v_rect_size.y, 0.0, 1.0) : 0.0;
    vec4 col = mix(v_top, v_bottom, t);
    vec2 p = local - v_rect_size * 0.5;
    float sd = rounded_box_sdf(p, v_rect_size * 0.5, v_radius);
    float aa = max(fwidth(sd), 1e-4);
    float cov = clamp(0.5 - sd / aa, 0.0, 1.0);
    out_color = vec4(col.rgb, col.a * cov);
}
