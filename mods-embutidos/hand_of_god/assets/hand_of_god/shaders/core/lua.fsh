#version 330
// Hand of God: a lua fora do céu (SolRenderer.haloLua/auraRoxa + SuperficieLunar do jar).
// O mapa (albedo, veias e fase das veias) é o do jar, gerado com a mesma semente.
// R = k (lua de perto x lua do céu), G = fase/7, B = energia roxa, A = visível.
#include <minecraft:globals.glsl>
#include <sunrise:pipeline_sprite.glsl>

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

// O mapa tem 512 x 256 texels: lido com filtro bilinear, como o jar lê os dele.
vec3 texel(float i, float j) {
    float u = (mod(i, 512.0) + 0.5) / 512.0;
    float v = (clamp(j, 0.0, 255.0) + 0.5) / 256.0;
    return sampleSprite(vec2(u, v)).rgb;
}
vec3 mapa(vec3 n) {
    float lon = atan(n.x, n.z);
    float lat = asin(clamp(n.y, -1.0, 1.0));
    float u = (lon / (2.0 * PI) + 0.5) * 512.0 - 0.5;
    float v = (lat / PI + 0.5) * 255.0;
    float i0 = floor(u);
    float j0 = clamp(floor(v), 0.0, 254.0);
    float fu = u - i0;
    float fv = v - j0;
    return mix(mix(texel(i0, j0), texel(i0 + 1.0, j0), fu),
               mix(texel(i0, j0 + 1.0), texel(i0 + 1.0, j0 + 1.0), fu), fv);
}
float suave(float a, float b, float x) {
    float t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
// SuperficieLunar.mascaraFase
float mascaraFase(vec2 q, int fase) {
    if (fase == 0) return 1.0;
    float escuro = 0.033816427;
    if (fase == 4) return escuro;
    float s = (fase < 4 ? -1.0 : 1.0) * 0.2;
    float d = length(vec2(q.x - s, q.y));
    return escuro + (1.0 - escuro) * clamp((d - 0.99) / 0.09, 0.0, 1.0);
}

float linguas(float ang, float t) {
    return 1.0 + 0.35 * sin(ang * 7.0 + t * 3.1) * sin(ang * 3.0 - t * 1.7) + 0.2 * sin(ang * 13.0 - t * 5.3);
}

void main() {
    float t = GameTime * 1200.0;
    vec2 p = texCoord0;
    float k = vertexColor.r;
    int fase = int(floor(vertexColor.g * 7.0 + 0.5));
    float cob = vertexColor.b;
    float some = vertexColor.a;
    vec2 q = (floor((p * 0.5 + 0.5) * 128.0) + 0.5) / 128.0 * 2.0 - 1.0;
    float r2 = dot(q, q);
    float alfa = clamp((1.0 - sqrt(r2)) * 32.0, 0.0, 1.0);
    if (alfa <= 0.0) discard;
    float ang = t * 0.02;
    float ca = cos(ang);
    float sa = sin(ang);
    float nz = sqrt(max(0.0, 1.0 - r2));
    vec3 n = vec3(q.x * ca - nz * sa, q.y, q.x * sa + nz * ca);
    vec3 m = mapa(n);
    float luz = 0.82 + 0.18 * nz;
    vec3 c = min(vec3(1.0), m.r * luz * vec3(0.93, 0.96, 1.04));
    if (cob > 0.0) {
        // SuperficieLunar.energia
        float vv = m.g;
        float ff = m.b * 2.0 - 1.0;
        float a = acos(clamp(nz, 0.0, 1.0)) / (PI * 0.5);
        float frente = cob * 1.4 - 0.2 + 0.16 * ff;
        float dentro = suave(frente + 0.03, frente - 0.1, a);
        float adiante = suave(frente + 0.24, frente, a);
        float borda = exp(-pow((a - frente) / 0.045, 2.0)) * min(1.0, (1.0 - cob) * 6.0);
        float pul = 0.62 + 0.38 * sin(t * 4.2 - ff * 9.0);
        float ex = dentro * 0.75;
        c *= mix(vec3(1.0), vec3(0.5, 0.36, 0.8), ex);
        float brilhoVeia = vv * (dentro + 0.9 * adiante * (1.0 - dentro)) * pul;
        float nucleo = max(0.0, vv - 0.62) * 2.4 * brilhoVeia;
        float difusa = dentro * 0.16 * pul;
        float b0 = borda * (0.45 + 0.55 * vv);
        c = min(vec3(1.0), c + ROXO * (1.15 * brilhoVeia + difusa) + nucleo * 0.7 + ROXO_CLARO * b0);
    }
    // A lua do céu (cinza, com a fase) por baixo, sumindo enquanto a de perto aparece.
    vec3 ceu = vec3(0.86, 0.88, 0.92);
    c = mix(ceu, c, k);
    c *= mascaraFase(q, fase);
    fragColor = vec4(c, alfa * some);
}
