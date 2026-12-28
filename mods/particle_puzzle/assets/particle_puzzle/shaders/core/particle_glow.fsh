#version 330

in vec2 texCoord0;
in vec4 vertexColor;

out vec4 fragColor;

void main() {
    float u = texCoord0.x;
    float v = texCoord0.y;

    // Mode 3 (v in [6, 7]): Warm rounded glowing Kongming sky lantern (Translucent pipeline)
    if (v >= 5.5) {
        vec2 p = vec2(u * 2.0 - 1.0, (v - 6.0) * 2.0 - 1.0);
        // Outer soft atmospheric aura around the paper lantern
        float r2 = dot(p, p);
        float aura = exp(-r2 * 3.4) * 0.42;

        // Slightly tapered lantern silhouette (rounder top dome, gently narrower base)
        float widthScale = mix(0.62, 0.44, clamp(p.y * 0.5 + 0.5, 0.0, 1.0));
        vec2 q = vec2(p.x / widthScale, (p.y + 0.04) / 0.72);
        // Superellipse dome (smooth rounded corners, zero square edges; NaN-safe base)
        float shapeDist = pow(max(abs(q.x), 0.0001), 3.2) + pow(max(abs(q.y), 0.0001), 2.8);
        float bodyMask = 1.0 - smoothstep(0.76, 1.06, shapeDist);

        // Warm gradient from amber-vermilion crown to incandescent golden flame heart
        float h = clamp(p.y * 0.5 + 0.5, 0.0, 1.0);
        vec3 crown = vec3(0.88, 0.28, 0.09);
        vec3 belly = vec3(1.00, 0.66, 0.22);
        vec3 bodyCol = mix(crown, belly, smoothstep(0.10, 0.85, h));

        // Inner candle flame glowing warmly near the bottom center
        vec2 flameD = p - vec2(0.0, 0.34);
        float flame = exp(-dot(flameD, flameD) * 24.0);
        bodyCol = mix(bodyCol, vec3(1.0, 0.97, 0.84), clamp(flame * 0.92, 0.0, 1.0));

        vec3 auraCol = vec3(1.0, 0.56, 0.18);
        float alpha = clamp(max(bodyMask * 0.94, aura), 0.0, 1.0) * vertexColor.a;
        if (alpha < 0.015) {
            discard;
        }
        vec3 finalRgb = mix(auraCol, bodyCol, bodyMask);
        fragColor = vec4(finalRgb, alpha);
        return;
    }

    // Mode 2 (v in [4, 5]): Feathered tapered optical laser beam / firework trail / golden waterfall thread
    if (v >= 3.5) {
        float x = u * 2.0 - 1.0;
        float y = clamp(v - 4.0, 0.0, 1.0);
        float halfW = mix(1.0, 0.16, y);
        float nx = x / halfW;
        float crossHalo = exp(-nx * nx * 4.8);
        float crossCore = exp(-nx * nx * 20.0);
        float headRound = smoothstep(0.0, 0.08, y);
        float tailFade = pow(max(1.0 - y, 0.0001), 1.55);
        float intensity = (crossHalo * 0.68 + crossCore * 0.72) * headRound * tailFade;
        float alpha = clamp(intensity * vertexColor.a, 0.0, 1.0);
        if (alpha < 0.01) {
            discard;
        }
        vec3 rgb = mix(vertexColor.rgb, vec3(1.0, 0.98, 0.92), clamp(crossCore * (1.0 - y * 0.65) * 0.78, 0.0, 1.0));
        fragColor = vec4(rgb, alpha);
        return;
    }

    // Mode 1 (v in [2, 3]): Delicate 4-point celestial star sparkle
    if (v >= 1.5) {
        vec2 p = vec2(u * 2.0 - 1.0, (v - 2.0) * 2.0 - 1.0);
        float r2 = dot(p, p);
        float edge = 1.0 - smoothstep(0.55, 1.0, r2);
        float rayH = exp(-abs(p.y) * 14.0) * exp(-abs(p.x) * 3.0);
        float rayV = exp(-abs(p.x) * 14.0) * exp(-abs(p.y) * 3.0);
        float core = exp(-r2 * 14.0);
        float intensity = clamp((rayH + rayV) * 0.85 + core * 0.95, 0.0, 1.25) * edge;
        float alpha = clamp(intensity * vertexColor.a, 0.0, 1.0);
        if (alpha < 0.01) {
            discard;
        }
        vec3 rgb = mix(vertexColor.rgb, vec3(1.0, 0.99, 0.94), clamp(core * 0.85, 0.0, 1.0));
        fragColor = vec4(rgb, alpha);
        return;
    }

    // Mode 0 (v in [0, 1]): Silky circular glowing stardust orb with pinpoint bright core
    vec2 p = vec2(u * 2.0 - 1.0, v * 2.0 - 1.0);
    float r2 = dot(p, p);
    float edge = 1.0 - smoothstep(0.55, 1.0, r2);
    float halo = exp(-r2 * 5.6);
    float core = exp(-r2 * 24.0);
    float intensity = (halo * 0.65 + core * 0.85) * edge;
    float alpha = clamp(intensity * vertexColor.a, 0.0, 1.0);
    if (alpha < 0.01) {
        discard;
    }
    vec3 rgb = mix(vertexColor.rgb, vec3(1.0, 0.99, 0.95), clamp(core * 0.72, 0.0, 1.0));
    fragColor = vec4(rgb, alpha);
}
