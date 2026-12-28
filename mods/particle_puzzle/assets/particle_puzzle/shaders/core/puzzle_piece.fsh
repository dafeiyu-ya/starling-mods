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
    vec4 color = tex * vertexColor;
#ifdef SHADER_BLOOM
    // HDR neon bloom output (> 1.0 RGB triggers Iris/Photon/Complementary/Starling Visuals bloom!)
    vec3 vivid = adjust_saturation(color.rgb, 1.34);
    vivid = pow(max(vivid, vec3(0.0)), vec3(0.92));
    color.rgb = vivid * 2.35;
#elif defined(SHADER_VIVID)
    // Rich contrast & brightness lift to prevent washed-out look under daytime/deferred shader packs
    vec3 vivid = adjust_saturation(color.rgb, 1.26);
    vivid = pow(max(vivid, vec3(0.0)), vec3(0.95));
    color.rgb = vivid * 1.60;
#else
    // Standard vanilla look
    color.rgb = min(color.rgb * 1.08, vec3(1.0));
#endif
    fragColor = color;
}
