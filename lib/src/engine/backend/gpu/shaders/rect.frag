// Kairux GPU rect fragment shader (Phase 05B).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag rect.frag -o rect.frag.spv
#version 450
layout(location = 0) in vec2 v_logical;
layout(location = 1) in vec2 v_rect_min;
layout(location = 2) in vec2 v_rect_size;
layout(location = 3) in float v_radius;
layout(location = 4) in vec4 v_top;
layout(location = 5) in vec4 v_bottom;
layout(location = 6) in vec2 v_grad_from;
layout(location = 7) in vec2 v_grad_to;
layout(location = 8) in vec2 v_grad_center;
layout(location = 9) in float v_grad_radius;
layout(location = 10) in float v_grad_kind;
layout(location = 11) in vec4 v_stops[8];
layout(location = 19) in vec4 v_stop_pos0;
layout(location = 20) in vec4 v_stop_pos1;
layout(location = 21) in float v_stop_count;
layout(location = 0) out vec4 out_color;
float rounded_box_sdf(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
float stop_position(int i) {
    return i < 4 ? v_stop_pos0[i] : v_stop_pos1[i - 4];
}
vec4 sample_stops(float t) {
    // Stops are premultiplied rgba; positions live in the two
    // packed vec4s. Interpolate premultiplied (CPU
    // Paint::sample semantics), then unpremultiply.
    int count = int(v_stop_count + 0.5);
    if (count <= 0) return vec4(0.0);
    if (count == 1 || t <= stop_position(0)) {
        vec4 s = v_stops[0];
        return vec4(s.rgb / max(s.w, 1e-4), s.w);
    }
    for (int i = 0; i < 7; i++) {
        if (i + 1 >= count) break;
        float p0 = stop_position(i);
        float p1 = stop_position(i + 1);
        if (t <= p1) {
            float span = p1 - p0;
            float f = span > 0.0 ? (t - p0) / span : 0.0;
            vec4 m = mix(v_stops[i], v_stops[i + 1], clamp(f, 0.0, 1.0));
            return vec4(m.rgb / max(m.w, 1e-4), m.w);
        }
    }
    vec4 s = v_stops[count - 1];
    return vec4(s.rgb / max(s.w, 1e-4), s.w);
}
void main() {
    vec2 local = v_logical - v_rect_min;
    vec4 col;
    if (v_grad_kind < 0.5) {
        float t = v_rect_size.y > 0.0 ? clamp(local.y / v_rect_size.y, 0.0, 1.0) : 0.0;
        col = mix(v_top, v_bottom, t);
    } else if (v_grad_kind < 1.5) {
        vec2 axis = v_grad_to - v_grad_from;
        float len2 = dot(axis, axis);
        float t = len2 > 0.0 ? clamp(dot(v_logical - v_grad_from, axis) / len2, 0.0, 1.0) : 0.0;
        col = sample_stops(t);
    } else {
        float t = 0.0;
        if (v_grad_radius > 0.0) {
            vec2 rel = v_logical - v_grad_center;
            float det = v_grad_from.x * v_grad_to.y - v_grad_from.y * v_grad_to.x;
            if (det != 0.0) {
                vec2 ab = vec2(rel.x * v_grad_to.y - rel.y * v_grad_to.x,
                               v_grad_from.x * rel.y - v_grad_from.y * rel.x) / det;
                t = clamp(length(ab), 0.0, 1.0);
            }
        }
        col = sample_stops(t);
    }
    vec2 p = local - v_rect_size * 0.5;
    float sd = rounded_box_sdf(p, v_rect_size * 0.5, v_radius);
    float aa = max(fwidth(sd), 1e-4);
    float cov = clamp(0.5 - sd / aa, 0.0, 1.0);
    out_color = vec4(col.rgb, col.a * cov);
}
