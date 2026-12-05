#version 330
// Hand of God: o sol fora do céu (SolRenderer + SuperficieSolar do jar, em GLSL).
// uv vai de -S a S em raios do sol. vertexColor: R = k (sol de perto x sol do céu),
// G = brilho do céu (só o halo), A = visível.
#include <minecraft:globals.glsl>

in vec2 texCoord0;
in vec4 vertexColor;
out vec4 fragColor;

float frac1(float v) { return v - floor(v); }

// SuperficieSolar.hash13
float hash13(vec3 p) {
    p = vec3(frac1(p.x * 0.1031), frac1(p.y * 0.1031), frac1(p.z * 0.1031));
    float d = p.x * (p.z + 31.32) + p.y * (p.y + 31.32) + p.z * (p.x + 31.32);
    p += d;
    return frac1((p.x + p.y) * p.z);
}

float vnoise(vec3 q) {
    vec3 i = floor(q);
    vec3 f = q - i;
    f = f * f * (3.0 - 2.0 * f);
    float a = mix(hash13(i), hash13(i + vec3(1.0, 0.0, 0.0)), f.x);
    float b = mix(hash13(i + vec3(0.0, 1.0, 0.0)), hash13(i + vec3(1.0, 1.0, 0.0)), f.x);
    float c = mix(hash13(i + vec3(0.0, 0.0, 1.0)), hash13(i + vec3(1.0, 0.0, 1.0)), f.x);
    float d = mix(hash13(i + vec3(0.0, 1.0, 1.0)), hash13(i + vec3(1.0, 1.0, 1.0)), f.x);
    return mix(mix(a, b, f.y), mix(c, d, f.y), f.z);
}

float fbm(vec3 q, int oitavas) {
    float a = 0.5;
    float s = 0.0;
    for (int i = 0; i < 4; ++i) {
        if (i >= oitavas) break;
        s += a * vnoise(q);
        q = q * 2.03 + vec3(1.7, 9.2, 3.1);
        a *= 0.5;
    }
    return s;
}

// SuperficieSolar.superficie
vec3 superficie(vec3 n, float mu, float t) {
    float g = fbm(vec3(n.x * 8.0, n.y * 8.0 + t * 0.2, n.z * 8.0 + t * 0.1), 4);
    float g2 = vnoise(n * 32.0 + vec3(t * 0.6));
    float gran = 0.72 + 0.38 * g + 0.15 * g2;
    float manchas = smoothstep(0.64, 0.7, fbm(n * 2.6 + vec3(20.0), 3));
    float limb = pow(clamp(mu, 0.0, 1.0), 0.45);
    vec3 c = vec3(1.0, mix(0.42, 0.93, limb), mix(0.06, 0.72, limb)) * gran;
    c = mix(c, vec3(0.3, 0.06, 0.0), manchas * 0.85);
    return c * (0.78 + 0.42 * limb);
}

// SolRenderer.corona, flares e brilho
float corona(float e) { return min(1.0, 0.90000004 / (e * e * 30.0 + e * 6.0 + 0.3)); }
float flares(float ang, float t) {
    return 1.0 + 0.45 * sin(ang * 9.0 + t * 3.0) * sin(ang * 5.0 - t * 2.0)
        + 0.3 * (0.5 + 0.5 * sin(ang * 3.0 + t * 0.8) * cos(ang * 7.0 - t * 1.3));
}

void main() {
    // O relógio do jogo em segundos (GameTime é a fração de 24000 ticks).
    float t = GameTime * 1200.0;
    float k = vertexColor.r;
    vec2 p = texCoord0;
#ifdef DISCO
    float some = vertexColor.a;
    // A textura do jar tem 64 pixels de lado: o disco fica pixelado igual.
    vec2 q = (floor((p * 0.5 + 0.5) * 64.0) + 0.5) / 64.0 * 2.0 - 1.0;
    float r2 = dot(q, q);
    float alfaDisco = clamp((1.0 - sqrt(r2)) * 32.0, 0.0, 1.0);
    vec4 cor = vec4(0.0);
    if (alfaDisco > 0.0 && k > 0.0) {
        float ang = t * 0.08;
        float ca = cos(ang);
        float sa = sin(ang);
        float nz = sqrt(max(0.0, 1.0 - r2));
        vec3 n = vec3(q.x * ca - nz * sa, q.y, q.x * sa + nz * ca);
        vec3 c = superficie(n, nz, t);
        cor = vec4(clamp(c, 0.0, 1.0), alfaDisco * k * some);
    }
    // O sol do céu (o quad do jogo, quatro raios de lado), sumindo enquanto o de perto aparece.
    if (k < 1.0) {
        vec2 a = abs(p);
        float m = max(a.x, a.y);
        if (m <= 4.0) {
            vec2 px = floor(p * 4.0);
            float nucleo = step(m, 1.0);
            float borda = step(m, 1.25) * (1.0 - nucleo);
            float glow = clamp(1.0 - (m - 1.0) / 3.0, 0.0, 1.0);
            vec3 cv = mix(vec3(1.0, 0.86, 0.38), vec3(1.0, 1.0, 0.84), nucleo);
            float av = max(max(nucleo, borda * 0.8), glow * glow * 0.18) * (1.0 - k) * some;
            cor = vec4(mix(cv, cor.rgb, cor.a), max(cor.a, av));
        }
    }
    if (cor.a <= 0.003) discard;
    fragColor = cor;
#else
    // HALO: R = coroa, G = brilho do céu.
    float coroa = vertexColor.r;
    float ceu = vertexColor.g;
    float rho = length(p);
    float e = rho - 1.0;
    if (e < 0.0 || e > 8.0) discard;
    float ang = atan(p.y, p.x);
    float c1 = coroa * corona(e) * flares(ang, t);
    float c2 = ceu * 1.3 * exp(-e / 0.55);
    float a = clamp(c1 + c2, 0.0, 1.0) * clamp((8.0 - e) / 2.0, 0.0, 1.0);
    float w = c1 + c2 <= 1.0e-5 ? 0.0 : c2 / (c1 + c2);
    if (a <= 0.002) discard;
    fragColor = vec4(1.0, mix(0.55, 0.62, w), mix(0.15, 0.3, w), a);
#endif
}
