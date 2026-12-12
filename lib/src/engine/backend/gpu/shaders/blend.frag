// Kairux GPU advanced blend composite (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag blend.frag -o blend.frag.spv
// Subpass 1 of the text render pass: binding 0 reads the
// destination snapshot (input attachment, same no-feedback
// ping-pong as glyph text), binding 1 samples the
// premultiplied layer surface. params0 = (group opacity,
// blend mode index, opaque-destination flag, -);
// tint.rgb = frame background (flatten target), tint.w
// unused. Equations mirror core::Premultiplied::blend
// exactly (Porter-Duff in/out scaling + W3C separable
// multiply/screen in premultiplied space).
#version 450
layout(input_attachment_index = 0, binding = 0) uniform subpassInput dst_color;
layout(set = 0, binding = 1) uniform sampler2D layer_tex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_logical;
layout(location = 2) in vec4 v_params0;
layout(location = 3) in vec4 v_params1;
layout(location = 4) in vec4 v_tint;
layout(location = 0) out vec4 out_color;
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
    vec4 src = texture(layer_tex, v_uv) * v_params0.x;
    vec4 snap = subpassLoad(dst_color);
    float opaque = step(0.5, v_params0.z);
    vec4 dst = mix(snap, vec4(snap.rgb, 1.0), opaque);
    vec4 res = blend_modes(src, dst, v_params0.y);
    // CPU main-surface rule: alpha-reducing results are
    // presented over the frame background instead of black.
    res = mix(res, vec4(res.rgb + v_tint.rgb * (1.0 - res.a), 1.0), opaque);
    out_color = res;
}
