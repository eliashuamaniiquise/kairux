// Kairux GPU vector-path advanced blend (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag vector_blend.frag -o vector_blend.frag.spv
// Subpass 1: binding 0 reads the destination snapshot
// (input attachment), binding 1 samples the coverage
// mask. The brush evaluates exactly like vector.frag
// (premultiplied stop interpolation in logical space);
// coverage x brush alpha forms the premultiplied source,
// then the shared blend equations of blend.frag apply
// (CPU composite_mask semantics with one blend/pixel).
#version 450
layout(input_attachment_index = 0, binding = 0) uniform subpassInput dst_color;
layout(set = 0, binding = 1) uniform sampler2D mask;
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
layout(location = 18) in float v_blend_mode;
layout(location = 19) in vec4 v_opaque_bg;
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
vec4 blend_modes(vec4 src, vec4 dst, float mode) {
    if (mode < 0.5) {
        return src + dst * (1.0 - src.a);
    } else if (mode < 1.5) {
        return src;
    } else if (mode < 2.5) {
        return dst + src * (1.0 - dst.a);
    } else if (mode < 3.5) {
        return src * dst.a;
    } else if (mode < 4.5) {
        return dst * src.a;
    }
    vec3 cs = src.a > 0.0 ? src.rgb / src.a : vec3(0.0);
    vec3 cb = dst.a > 0.0 ? dst.rgb / dst.a : vec3(0.0);
    vec3 b = mode < 5.5 ? cs * cb : 1.0 - (1.0 - cs) * (1.0 - cb);
    float sa = src.a;
    float ba = dst.a;
    float ao = sa + ba - sa * ba;
    vec3 rgb = sa * (1.0 - ba) * cs + sa * ba * b + (1.0 - sa) * ba * cb;
    return vec4(rgb, ao);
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
    float sa = col.a * cov;
    vec4 src = vec4(col.rgb * sa, sa);
    vec4 snap = subpassLoad(dst_color);
    float opaque = step(0.5, v_opaque_bg.w);
    vec4 dst = mix(snap, vec4(snap.rgb, 1.0), opaque);
    vec4 res = blend_modes(src, dst, v_blend_mode);
    res = mix(res, vec4(res.rgb + v_opaque_bg.rgb * (1.0 - res.a), 1.0), opaque);
    out_color = res;
}
