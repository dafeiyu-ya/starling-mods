#version 330

in vec2 texCoord0;
in vec4 vertexColor;

out vec4 fragColor;

void main() {
    float u = texCoord0.x;
    float v = texCoord0.y;

    // Mode 3 (v in [6, 7]): Ethereal flowing Aurora Veil ribbon (soft wide curtain with wave sheen)
    if (v >= 5.5) {
        float x = u * 2.0 - 1.0;
        float y = clamp(v - 6.0, 0.0, 1.0);
        float edgeX = 1.0 - smoothstep(0.35, 1.0, abs(x));
        float wave = 0.72 + 0.28 * sin(x * 4.5 + y * 6.28318);
        float core = exp(-x * x * 7.0);
        float endFade = smoothstep(0.0, 0.08, y) * smoothstep(1.0, 0.92, y);
        float intensity = (edgeX * 0.58 * wave + core * 0.55) * endFade;
        float alpha = clamp(intensity * vertexColor.a, 0.0, 1.0);
        if (alpha < 0.01) {
            discard;
        }
        vec3 rgb = mix(vertexColor.rgb, vec3(0.95, 1.0, 0.98), clamp(core * 0.65, 0.0, 1.0));
        fragColor = vec4(rgb, alpha);
        return;
    }

    // Mode 2 (v in [4, 5]): Continuous silky luminous neon-starlight Ribbon segment!
    if (v >= 3.5) {
        float x = u * 2.0 - 1.0;
        float halo = exp(-x * x * 4.2);
        float core = exp(-x * x * 22.0);
        float edge = 1.0 - smoothstep(0.65, 1.0, abs(x));
        float intensity = (halo * 0.68 + core * 0.85) * edge;
        float alpha = clamp(intensity * vertexColor.a, 0.0, 1.0);
        if (alpha < 0.01) {
            discard;
        }
        vec3 rgb = mix(vertexColor.rgb, vec3(1.0, 0.99, 0.94), clamp(core * 0.82, 0.0, 1.0));
        fragColor = vec4(rgb, alpha);
        return;
    }

    // Mode 1 (v in [2, 3]): Delicate 4-point celestial star sparkle
    if (v >= 1.5) {
        vec2 p = vec2(u * 2.0 - 1.0, (v - 2.0) * 2.0 - 1.0);
        float r2 = dot(p, p);
        float edge = 1.0 - smoothstep(0.55, 1.0, r2);
        float rayH = exp(-abs(p.y) * 13.5) * exp(-abs(p.x) * 2.8);
        float rayV = exp(-abs(p.x) * 13.5) * exp(-abs(p.y) * 2.8);
        float core = exp(-r2 * 14.0);
        float intensity = clamp((rayH + rayV) * 0.88 + core * 0.92, 0.0, 1.25) * edge;
        float alpha = clamp(intensity * vertexColor.a, 0.0, 1.0);
        if (alpha < 0.01) {
            discard;
        }
        vec3 rgb = mix(vertexColor.rgb, vec3(1.0, 0.99, 0.95), clamp(core * 0.86, 0.0, 1.0));
        fragColor = vec4(rgb, alpha);
        return;
    }

    // Mode 0 (v in [0, 1]): Silky circular glowing stardust orb with bright core
    vec2 p = vec2(u * 2.0 - 1.0, v * 2.0 - 1.0);
    float r2 = dot(p, p);
    float edge = 1.0 - smoothstep(0.55, 1.0, r2);
    float halo = exp(-r2 * 5.2);
    float core = exp(-r2 * 22.0);
    float intensity = (halo * 0.68 + core * 0.88) * edge;
    float alpha = clamp(intensity * vertexColor.a, 0.0, 1.0);
    if (alpha < 0.01) {
        discard;
    }
    vec3 rgb = mix(vertexColor.rgb, vec3(1.0, 0.99, 0.95), clamp(core * 0.74, 0.0, 1.0));
    fragColor = vec4(rgb, alpha);
}
