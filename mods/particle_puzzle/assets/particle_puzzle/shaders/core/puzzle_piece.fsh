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
#ifdef SHADER_PACK
    // Under Iris/Photon/BSL/Complementary shader packs, mod pipelines draw into `colortex0`
    // BEFORE `composite` + `final` (which apply night auto-exposure & linear->sRGB gamma!).
    // Decoding sRGB -> true linear (`pow(rgb, 2.2)`) cancels double-gamma milky haze, and
    // `vertexColor.rgb` supplies calibrated exposure compensation (0.16 / 0.28 / 0.46) so
    // images stay deep, vivid, and NEVER blow out to white!
    vec3 lin = pow(max(tex.rgb, vec3(0.0)), vec3(2.2));
    lin = adjust_saturation(lin, 1.15);
    fragColor = vec4(lin * vertexColor.rgb, tex.a * vertexColor.a);
#else
    // Vanilla (no shader pack): exact faithful sRGB color modulated cleanly by vertexColor.
    fragColor = vec4(clamp(tex.rgb * vertexColor.rgb, vec3(0.0), vec3(1.0)), tex.a * vertexColor.a);
#endif
}
