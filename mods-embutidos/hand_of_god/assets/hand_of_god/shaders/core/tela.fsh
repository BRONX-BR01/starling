#version 330
// Hand of God: `lente.fsh` do jar (a lente gravitacional do sol e a onda de choque), sobre a cópia
// da tela (`sunrise:scene_color`) e a profundidade do mundo, numa passada que desenha por cima da
// cor do mundo (`FrameTarget::MainColor`, depois de `AfterLevel`).
// As contas do jar rodam nas coordenadas de tela do OpenGL (v para cima); a leitura das texturas
// vira para as do wgpu (v para baixo). A profundidade do Sunrise é Z invertido de 0 a 1: o céu é 0.

uniform sampler2D SceneSampler;
uniform sampler2D DepthSampler;

layout(std140) uniform HogTela {
    vec4 Onda;
    vec4 Onda2;
    vec4 Onda3;
    vec4 Lente;
    vec4 LenteCor;
    vec4 Info;
    mat4 InvProjVista;
};

out vec4 fragColor;

// Mão de Deus: lente gravitacional em volta do sol.
// lente = (centro u, centro v, raio do sol em alturas de tela, força); força 0 = imagem intacta.
// Puxa a imagem para o sol (amostra mais longe do centro), anel fino e brilhante perto da borda
// (anel de Einstein) e leve ondulação de calor. Dentro do disco do sol não mexe.
// cor = (r, g, b, mistura): tom do anel e de um véu leve na área da lente (a Lua coberta de energia roxa);
// mistura 0 = anel quente do sol, sem véu.
void solNaMaoLenteAplicar(inout vec2 uv, out vec3 anel, vec4 lente, vec4 cor, float tempo, float aspecto) {
    anel = vec3(0.0);
    if (lente.w <= 0.0 || lente.z <= 0.0) return;
    vec2 escala = vec2(aspecto, 1.0);
    vec2 p = (uv - lente.xy) * escala;
    float d = length(p);
    if (d < 1e-5) return;
    float R = lente.z;
    float f = lente.w;
    vec2 dir = p / d;
    float fora = smoothstep(R, R * 1.35, d);
    float alcance = exp(-(d - R) / (R * 5.0));
    float puxao = f * 0.35 * R * R / max(d, R) * fora * alcance;
    float calor = f * 0.0025 * exp(-max(d - R, 0.0) / (R * 1.5)) * fora;
    vec2 onda = vec2(sin(p.y * 140.0 + tempo * 7.0) * sin(p.x * 37.0 - tempo * 3.1),
                     sin(p.x * 130.0 - tempo * 6.0) * sin(p.y * 41.0 + tempo * 2.3));
    vec2 q = p + dir * puxao + onda * calor;
    uv = clamp(lente.xy + q / escala, vec2(0.0), vec2(1.0));
    float largura = max(R * 0.035, 0.0015);
    float x = (d - R * 1.3) / largura;
    vec3 corAnel = mix(vec3(1.0, 0.86, 0.62), cor.rgb, clamp(cor.a, 0.0, 1.0));
    anel = corAnel * (min(f, 2.0) * 0.5 * exp(-x * x));
    // véu: um brilho tênue na área puxada pela lente
    anel += cor.rgb * (clamp(cor.a, 0.0, 1.0) * min(f, 2.0) * 0.07 * fora * exp(-(d - R) / (R * 2.5)));
}

// Mão de Deus: onda de choque do impacto, definida no mundo (cola no terreno).
// rel   = posição do pixel em relação à câmera, reconstruída da profundidade (no céu: só a direção vale).
// ceu   = 1 se o pixel é céu (profundidade 1).
// onda  = (centro - câmera: x, y, z; raio atual da frente, blocos)
// onda2 = (largura da borda, força (0 = sem onda), chão no impacto - câmera.y, altura da poeira)
// onda3 = (raio da cratera, progresso 0..1, 1 = Lua (azul-branco), 1 = energia roxa na borda)
// tela  = tamanho da tela em pixels.
// Saídas: desvio da coordenada de tela (distorção), brilho somado e poeira (rgb, alfa) misturada por cima.
// Precisa ser chamada fora de qualquer if (usa dFdx/dFdy).
void solNaMaoOndaAplicar(vec3 rel, float ceu, vec4 onda, vec4 onda2, vec4 onda3, float tempo, vec2 tela,
                  out vec2 desvio, out vec3 brilho, out vec4 poeira) {
    desvio = vec2(0.0);
    brilho = vec3(0.0);
    poeira = vec4(0.0);
    vec2 q = rel.xz - onda.xz;
    float d = length(q);
    vec2 grad = vec2(dFdx(d), dFdy(d));
    float forca = onda2.y;
    if (forca <= 0.0 || onda.w <= 0.0) return;

    float R = onda.w;
    float w = max(onda2.x, 0.5);
    float yChao = onda2.z;
    float hPo = max(onda2.w, 1.0);
    float rc = max(onda3.x, 1.0);
    vec3 corBorda = mix(mix(vec3(1.0, 0.82, 0.55), vec3(0.72, 0.86, 1.0), onda3.z), vec3(0.80, 0.45, 1.0), onda3.w);
    vec3 corPoeira = mix(vec3(0.62, 0.45, 0.32), vec3(0.62, 0.7, 0.8), onda3.z);
    float pxTela = tela.y;

    // ---- no chão (e no que estiver em pé perto dele) ----
    if (ceu < 0.5) {
        float h = rel.y - yChao;
        float janela = smoothstep(-rc * 2.0, -rc * 1.6, h) * (1.0 - smoothstep(hPo * 2.5, hPo * 5.0, h));
        float x = (d - R) / w;
        float frente = exp(-4.0 * x * x);
        // poeira baixa logo atrás da frente, caindo para dentro
        float atras = x < 0.0 ? smoothstep(0.0, -0.6, x) * exp(x / 3.5) : 0.0;
        // ruído angular para a borda não ser um círculo perfeito
        float ang = atan(q.y, q.x);
        float rugas = 0.75 + 0.25 * sin(ang * 23.0 + tempo * 3.0) * sin(ang * 7.0 - tempo * 1.7);
        brilho += corBorda * (forca * 2.2 * frente * rugas * janela);
        poeira = vec4(corPoeira, clamp(forca * 0.7 * atras * janela * rugas, 0.0, 0.85));
        // refração: a imagem empurrada para fora e puxada para dentro em volta da frente
        float g = length(grad);
        if (g > 1e-6) {
            vec2 dir = grad / g;
            float px = forca * 0.018 * pxTela * x * exp(-1.5 * x * x) * janela;
            desvio -= dir * px / tela;
        }
    }

    // ---- cortina de poeira e calor sobre a frente (vista também contra o céu) ----
    vec3 r = normalize(rel);
    float tMax = ceu > 0.5 ? 1.0e5 : length(rel);
    vec2 rx = r.xz;
    float a = dot(rx, rx);
    if (a > 1e-6) {
        float b = -2.0 * dot(rx, onda.xz);
        float c = dot(onda.xz, onda.xz) - R * R;
        float disc = b * b - 4.0 * a * c;
        if (disc > 0.0) {
            float s = sqrt(disc);
            float cortina = 0.0;
            for (int i = 0; i < 2; i++) {
                float t = (-b + (i == 0 ? -s : s)) / (2.0 * a);
                if (t <= 0.0 || t >= tMax) continue;
                float h = t * r.y - yChao;
                float perfil = smoothstep(-hPo * 0.6, 0.0, h) * exp(-max(h, 0.0) / hPo);
                // de lado (raio quase tangente) a cortina fica mais densa
                float tang = clamp(w * 2.0 / max(s / sqrt(a), 1e-3), 0.0, 1.5);
                cortina += perfil * 0.5 * (1.0 + tang);
            }
            cortina = clamp(cortina, 0.0, 1.5);
            brilho += corBorda * (forca * 0.6 * cortina);
            poeira.a = clamp(poeira.a + forca * 0.35 * cortina, 0.0, 0.85);
            poeira.rgb = corPoeira;
            vec2 onda2d = vec2(sin(r.y * 380.0 + tempo * 21.0) * sin(r.x * 97.0 - tempo * 9.0),
                               cos(r.z * 330.0 - tempo * 17.0) * sin(r.y * 120.0 + tempo * 11.0));
            desvio += onda2d * (forca * 0.006 * pxTela * min(cortina, 1.0)) / tela;
        }
    }
}

vec3 lerCor(vec2 uvGl) {
    return texture(SceneSampler, vec2(uvGl.x, 1.0 - uvGl.y)).rgb;
}

void main() {
    vec2 tela = vec2(textureSize(SceneSampler, 0));
    vec2 texCoord = vec2(gl_FragCoord.x / tela.x, 1.0 - gl_FragCoord.y / tela.y);
    ivec2 tamProf = textureSize(DepthSampler, 0);
    ivec2 px = clamp(ivec2(vec2(gl_FragCoord.x / tela.x, gl_FragCoord.y / tela.y) * vec2(tamProf)),
                     ivec2(0), tamProf - 1);
    float prof = texelFetch(DepthSampler, px, 0).r;
    float ceu = prof <= 0.0 ? 1.0 : 0.0;
    vec4 p = InvProjVista * vec4(texCoord * 2.0 - 1.0, max(prof, 1e-6), 1.0);
    vec3 rel = p.xyz / p.w;
    float tempo = Info.x;
    vec2 desvio;
    vec3 brilho;
    vec4 poeira;
    solNaMaoOndaAplicar(rel, ceu, Onda, Onda2, Onda3, tempo, tela, desvio, brilho, poeira);

    vec2 uv = clamp(texCoord + desvio, vec2(0.0), vec2(1.0));
    vec3 anel;
    solNaMaoLenteAplicar(uv, anel, Lente, LenteCor, tempo, tela.x / tela.y);
    vec3 cor = lerCor(uv);
    cor = mix(cor, poeira.rgb, poeira.a) + brilho;
    cor = cor + anel;
    // Supervelocidade (`CameraLentaCliente`): o mundo dessaturado e azulado, com vinheta.
    float lenta = Info.y;
    if (lenta > 0.0) {
        float l = dot(cor, vec3(0.299, 0.587, 0.114));
        cor = mix(cor, vec3(l) * vec3(0.80, 0.92, 1.10), 0.6 * lenta);
        vec2 d = (texCoord - 0.5) * vec2(tela.x / tela.y, 1.0);
        cor *= 1.0 - 0.45 * lenta * smoothstep(0.35, 0.85, length(d));
    }
    // O rebobinar da Manipulação Temporal: dessaturado e sépia.
    if (Info.w > 0.0) {
        float l = dot(cor, vec3(0.299, 0.587, 0.114));
        vec3 sep = vec3(l * 1.07, l * 0.93, l * 0.72);
        cor = mix(cor, sep, Info.w);
        vec2 d = (texCoord - 0.5) * vec2(tela.x / tela.y, 1.0);
        cor *= 1.0 - 0.35 * Info.w * smoothstep(0.4, 0.9, length(d));
    }
    // O clarão branco do Void (`QuadrosTela.claraoCurto`).
    cor = mix(cor, vec3(1.0), clamp(Info.z, 0.0, 1.0));
    fragColor = vec4(cor, 1.0);
}
