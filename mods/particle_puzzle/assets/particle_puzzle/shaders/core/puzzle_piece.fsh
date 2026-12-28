#version 330

uniform sampler2D PuzzleTex;

in vec2 texCoord0;
in vec4 vertexColor;

out vec4 fragColor;

vec3 adjust_saturation(vec3 c, float sat) {
    float luma = dot(c, vec3(0.2126, 0.7152, 0.0722));
    return max(mix(vec3(luma), c, sat), vec3(0.0));
}

void main() {
    vec4 tex = texture(PuzzleTex, texCoord0);
    if (tex.a < 0.02) {
        discard;
    }
    // Engine automatically decodes gamma -> linear on HDR/shader-pack frames AFTER main(),
    // so multiplying gamma-space RGB by >1.4 would blow out highlights to milky white under ACES!
    vec4 color = tex * vertexColor;
#ifdef SHADER_BLOOM
    // Crisp contrast & rich colors, with gentle HDR lift ONLY on bright highlights (>0.68 luma)
    vec3 c = pow(max(color.rgb, vec3(0.0)), vec3(1.14));
    c = adjust_saturation(c, 1.24);
    float luma = dot(c, vec3(0.2126, 0.7152, 0.0722));
    float hl = smoothstep(0.68, 1.0, luma);
    color.rgb = c * (0.98 + hl * 0.34);
#elif defined(SHADER_VIVID)
    // Clear, high-contrast anti-haze curve for Photon/BSL/Complementary shader packs (zero white-out!)
    vec3 c = pow(max(color.rgb, vec3(0.0)), vec3(1.18));
    c = adjust_saturation(c, 1.20);
    color.rgb = clamp(c * 0.96, vec3(0.0), vec3(1.02));
#else
    // Faithful 1:1 original artwork colors
    color.rgb = clamp(color.rgb, vec3(0.0), vec3(1.0));
#endif
    fragColor = color;
}
