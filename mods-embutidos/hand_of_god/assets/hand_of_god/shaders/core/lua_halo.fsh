#version 330
// Hand of God: a lua fora do céu (SolRenderer.haloLua/auraRoxa + SuperficieLunar do jar).
// O mapa (albedo, veias e fase das veias) é o do jar, gerado com a mesma semente.
// HALO: R = brilho, G = energia roxa.
#include <minecraft:globals.glsl>

in vec2 texCoord0;
in vec4 vertexColor;
out vec4 fragColor;

const float PI = 3.14159265;
const vec3 ROXO = vec3(0.7, 0.3, 1.0);
const vec3 ROXO_CLARO = vec3(0.92, 0.72, 1.0);
const vec3 PRATA = vec3(0.78, 0.86, 1.0);

float pulsoEnergia(float s) {
    float a = 0.5 + 0.5 * sin(s * 2.6);
    float b = max(0.0, sin(s * 5.2 + 0.6));
    return clamp(0.55 + 0.3 * a + 0.25 * b * b, 0.0, 1.0);
}


float linguas(float ang, float t) {
    return 1.0 + 0.35 * sin(ang * 7.0 + t * 3.1) * sin(ang * 3.0 - t * 1.7) + 0.2 * sin(ang * 13.0 - t * 5.3);
}

void main() {
    float t = GameTime * 1200.0;
    vec2 p = texCoord0;
    float a = vertexColor.r;
    float cob = vertexColor.g;
    float rho = length(p);
    float e = rho - 1.0;
    if (e < 0.0 || e > 4.0) discard;
    vec3 cor = mix(PRATA, ROXO, cob);
    float g = a * 0.55 * exp(-e / 0.35);
    vec4 halo = vec4(cor, clamp(g, 0.0, 1.0));
    if (cob > 0.0) {
        float ang = atan(p.y, p.x);
        float l = linguas(ang, t);
        float eA = e / max(l, 0.2);
        float aura = min(1.0, 0.6 * exp(-eA / 0.55) * (0.7 + 0.3 * l)) * a * cob * (0.75 + 0.25 * pulsoEnergia(t));
        aura *= clamp((2.5 - eA) / 0.6, 0.0, 1.0);
        halo = vec4(mix(halo.rgb, ROXO, aura / max(aura + halo.a, 1.0e-4)), clamp(halo.a + aura, 0.0, 1.0));
    }
    if (halo.a <= 0.002) discard;
    fragColor = halo;
}
