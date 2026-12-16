// Kairux GPU vector-path fragment shader (Phase 05C).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag vector.frag -o vector.frag.spv
// Samples the CPU-rasterized coverage mask (binding 0,
// NEAREST) and evaluates the paint brush at the fragment's
// logical position, mirroring Paint::sample semantics:
// premultiplied stop interpolation, then one encoded-space
// SourceOver blend (fixed-function) with coverage folded
// into alpha exactly once.
#version 450
layout(set = 0, binding = 0) uniform sampler2D mask;
layout(location = 0) in vec2 v_logical;
layout(location = 1) in vec2 v_uv;
layout(location = 2) in vec2 v_grad_from;
layout(location = 3) in vec2 v_grad_to;
layout(location = 4) in vec2 v_grad_center;
layout(location = 5) in float v_grad_radius;
layout(location = 6) in float v_grad_kind;
layout(location = 7) in vec4 v_stops[8];
layout(location = 15) in vec4 v_stop_pos0;
layout(location = 16) in vec4 v_stop_pos1;
layout(location = 17) in float v_stop_count;
layout(location = 0) out vec4 out_color;
float stop_position(int i) {
    return i < 4 ? v_stop_pos0[i] : v_stop_pos1[i - 4];
}
vec4 sample_stops(float t) {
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
    float cov = texture(mask, v_uv).r;
    vec4 col;
    if (v_grad_kind < 1.5) {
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
    out_color = vec4(col.rgb, col.a * cov);
}
