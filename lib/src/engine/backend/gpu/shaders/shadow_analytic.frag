// Kairux GPU legacy elevation shadow (Phase 05D).
// Regenerate SPIR-V (committed next to this source):
//   glslc -fshader-stage=frag shadow_analytic.frag -o shadow_analytic.frag.spv
// Replicates Painter::shadow's analytic falloff on the
// opaque main surface: rounded-box corner distance in
// physical pixels, quadratic falloff over the spread,
// peak alpha from the elevation depth, and the central
// band hidden behind the card. params0 = (rect_x,
// rect_y, rect_w, rect_h) physical; params1 = (radius,
// offset, spread, peak); tint.rgb = straight shadow
// color; v_uv = (left_edge_px, right_edge_px, -, -).
#version 450
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_logical;
layout(location = 2) in vec4 v_params0;
layout(location = 3) in vec4 v_params1;
layout(location = 4) in vec4 v_tint;
layout(location = 0) out vec4 out_color;
void main() {
    vec2 rect = v_params0.xy;
    vec2 size = v_params0.zw;
    float radius = v_params1.x;
    float offset = v_params1.y;
    float spread = v_params1.z;
    float peak = v_params1.w;
    vec2 local = v_logical - rect;
    float dx = abs(local.x - size.x * 0.5) - size.x * 0.5 + radius;
    float dy = abs(local.y - size.y * 0.5 - offset) - size.y * 0.5 + radius;
    float corner = (dx > 0.0 && dy > 0.0) ? sqrt(dx * dx + dy * dy) : max(dx, dy);
    float d = max(corner - radius, 0.0);
    float opacity = spread > 0.0001 ? clamp(1.0 - d / spread, 0.0, 1.0) : 0.0;
    float cov = opacity * opacity * peak;
    if (local.y >= 0.0 && local.y < size.y && v_logical.x >= v_uv.x && v_logical.x < v_uv.y) {
        cov = 0.0;
    }
    float a = clamp(floor(cov), 0.0, 255.0) / 255.0;
    out_color = vec4(v_tint.rgb, a);
}
