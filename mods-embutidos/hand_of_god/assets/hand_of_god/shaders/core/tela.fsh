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
    vec4 Real;
    vec4 Real2;
    vec4 Real3;
    vec4 Tempo1;
    vec4 Tempo2;
    vec4 Tempo3;
    vec4 Tempo4;
    mat4 ProjVista;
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

// A profundidade como o jar a lê (1 = céu), nas coordenadas do OpenGL.
float profJar(vec2 uvGl) {
    ivec2 t = textureSize(DepthSampler, 0);
    ivec2 q = clamp(ivec2(vec2(uvGl.x, 1.0 - uvGl.y) * vec2(t)), ivec2(0), t - 1);
    return texelFetch(DepthSampler, q, 0).r <= 0.0 ? 1.0 : 0.5;
}


// Mão de Deus: Realidade. A "costura" da onda que reescreve o mundo (borda brilhante na cor do bioma novo, com
// refração, colada no terreno e como uma cortina fina contra o céu) e a neblina na borda do raio, na mesma cor,
// escondendo o mundo que não mudou.
// rel   = posição do pixel em relação à câmera, reconstruída da profundidade (no céu: só a direção vale).
// ceu   = 1 se o pixel é céu (profundidade 1).
// real  = (centro - câmera: x, y, z; raio atual da frente, blocos)
// real2 = (cor dominante do bioma novo: r, g, b; força da costura, 0 = sem onda)
// real3 = (raio da área, força da neblina 0..1, chão no centro - câmera.y, 1 = desfeita)
// Saídas: desvio da coordenada de tela e brilho somados aos da onda de choque; neblina (rgb, alfa) por cima de tudo.
// Precisa ser chamada fora de qualquer if (usa dFdx/dFdy).
void solNaMaoRealidadeAplicar(vec3 rel, float ceu, vec4 real, vec4 real2, vec4 real3, float tempo, vec2 tela,
                              inout vec2 desvio, inout vec3 brilho, out vec4 nevoa) {
    nevoa = vec4(0.0);
    vec2 q = rel.xz - real.xz;
    float d = length(q);
    vec2 grad = vec2(dFdx(d), dFdy(d));
    float forca = real2.w;
    float nf = real3.y;
    if (forca <= 0.0 && nf <= 0.0) return;
    vec3 cor = real2.rgb;
    float R = real.w;
    float yChao = real3.z;
    // a frente começa (e termina, na desfeita) em volta de quem fez o gesto: some nos primeiros/últimos blocos
    forca *= smoothstep(3.0, 12.0, R);

    if (forca > 0.0) {
        // ---- no terreno ----
        if (ceu < 0.5) {
            float h = rel.y - yChao;
            // longe do chão do centro some; colado na câmera também (sem clarão na tela inteira)
            float janela = (1.0 - smoothstep(20.0, 44.0, abs(h))) * smoothstep(2.0, 8.0, length(rel));
            float w = 1.8;
            float x = (d - R) / w;
            float ang = atan(q.y, q.x);
            float rugas = 0.7 + 0.3 * sin(ang * 31.0 + tempo * 5.0) * sin(ang * 9.0 - tempo * 2.3);
            brilho += cor * (forca * 1.5 * exp(-3.0 * x * x) * rugas * janela);
            // fio claro no meio da costura
            brilho += mix(cor, vec3(1.0), 0.6) * (forca * 0.9 * exp(-30.0 * x * x) * janela);
            float g = length(grad);
            if (g > 1e-6) {
                vec2 dir = grad / g;
                float px = forca * 0.014 * tela.y * x * exp(-1.5 * x * x) * janela;
                desvio -= dir * px / tela;
            }
        }
        // ---- cortina fina sobre a frente (vista também contra o céu) ----
        vec3 r = normalize(rel);
        float tMax = ceu > 0.5 ? 1.0e5 : length(rel);
        vec2 rx = r.xz;
        float a = dot(rx, rx);
        if (a > 1e-6 && R > 0.5) {
            float b = -2.0 * dot(rx, real.xz);
            float c = dot(real.xz, real.xz) - R * R;
            float disc = b * b - 4.0 * a * c;
            if (disc > 0.0) {
                float s = sqrt(disc);
                float cortina = 0.0;
                for (int i = 0; i < 2; i++) {
                    float t = (-b + (i == 0 ? -s : s)) / (2.0 * a);
                    if (t <= 0.0 || t >= tMax) continue;
                    float h = t * r.y - yChao;
                    float perfil = smoothstep(-3.0, 0.0, h) * exp(-max(h, 0.0) / 7.0) * smoothstep(4.0, 14.0, t);
                    float tang = clamp(3.6 / max(s / sqrt(a), 1e-3), 0.0, 1.5);
                    cortina += perfil * 0.5 * (1.0 + tang);
                }
                cortina = clamp(cortina, 0.0, 1.5);
                brilho += cor * (forca * 0.35 * cortina);
                vec2 tremido = vec2(sin(r.y * 300.0 + tempo * 19.0) * sin(r.x * 90.0 - tempo * 7.0),
                                    cos(r.z * 280.0 - tempo * 15.0) * sin(r.y * 110.0 + tempo * 9.0));
                desvio += tremido * (forca * 0.005 * tela.y * min(cortina, 1.0)) / tela;
            }
        }
    }

    // ---- neblina na borda do raio ----
    if (nf > 0.0) {
        float Ra = real3.x;
        float alfa;
        if (ceu < 0.5) {
            alfa = smoothstep(Ra - 16.0, Ra + 4.0, d);
        } else {
            // céu: perto do horizonte o olhar sai da área
            vec3 r = normalize(rel);
            alfa = 1.0 - smoothstep(0.0, 0.28, r.y);
        }
        nevoa = vec4(mix(cor, vec3(0.80, 0.82, 0.86), 0.3), clamp(alfa * nf, 0.0, 1.0) * 0.94);
    }
}

// Mão de Deus: Manipulação do Tempo.
// - rastro leve no céu girando rápido (sol, lua e estrelas), proporcional à velocidade: cada pixel de céu puxa para o
//   bem mais claro que estava ali um instante antes, girando a direção para trás em volta do eixo do céu;
// - relógio sutil no chão em volta de quem acelera (aro, 12 marcas e o ponteiro na hora do dia);
// - voltando no tempo: ondas de distorção concêntricas em volta do jogador, andando para dentro, e a imagem
//   levemente dessaturada e puxada para o sépia.
// rel  = posição do pixel em relação à câmera, reconstruída da profundidade (no céu: só a direção vale).
// ceu  = 1 se o pixel é céu (profundidade 1).
// t1   = (pés de quem acelera - câmera: x, y, z; força do relógio 0..1)
// t2   = (eixo de rotação do céu no mundo: x, y, z; ângulo do rastro em radianos, com o sinal do giro)
// t3   = (sépia 0..1, força das ondas 0..1, ângulo do ponteiro, tempo em s)
// t4   = (jogador que volta - câmera: x, y, z; câmera lenta 0..1: dessaturação azulada e vinheta)
// O hospedeiro define lerCor(uv) (cor da tela) e profJar(uv) (profundidade) antes de incluir.
// solNaMaoTempoAplicar precisa ser chamada fora de qualquer if (usa dFdx/dFdy).

void solNaMaoTempoAplicar(vec3 rel, float ceu, vec2 uv, vec4 t1, vec4 t3, vec4 t4, vec2 tela,
                          inout vec2 desvio, inout vec3 brilho) {
    // ---- ondas da volta, em volta do jogador ----
    vec2 q = rel.xz - t4.xz;
    float d = length(q);
    vec2 grad = vec2(dFdx(d), dFdy(d));
    float ondas = t3.y;
    if (ondas > 0.0) {
        if (ceu < 0.5) {
            float h = rel.y - t4.y;
            float janela = (1.0 - smoothstep(10.0, 26.0, abs(h))) * smoothstep(0.8, 3.0, d);
            // fase cresce com o tempo: as cristas andam para dentro (o tempo correndo para trás)
            float fase = d / 5.0 + t3.w * 1.4;
            float onda = sin(fase * 6.2831853);
            float env = exp(-d / 26.0) * janela * ondas;
            float g = length(grad);
            if (g > 1e-6) desvio -= (grad / g) * onda * env * 0.0055 * tela.y / tela;
            brilho += vec3(0.95, 0.78, 0.52) * pow(max(onda, 0.0), 10.0) * env * 0.10;
        }
        // tela inteira (também o céu): ondulação radial leve em volta do centro
        vec2 c = uv - 0.5;
        c.x *= tela.x / tela.y;
        float r = length(c);
        if (r > 1e-4) {
            float w = sin((r * 9.0 + t3.w * 1.1) * 6.2831853) * smoothstep(0.05, 0.35, r);
            desvio -= (c / r) * w * ondas * 0.0016 * vec2(tela.y / tela.x, 1.0);
        }
    }

    // ---- relógio no chão ----
    float rf = t1.w;
    if (rf > 0.0 && ceu < 0.5) {
        vec2 p = rel.xz - t1.xz;
        float dd = length(p);
        float h = rel.y - t1.y;
        float janela = 1.0 - smoothstep(0.35, 1.1, abs(h));
        float R = 2.4;
        float aro = exp(-pow((dd - R) / 0.045, 2.0)) + 0.45 * exp(-pow((dd - R * 0.93) / 0.025, 2.0));
        float ang = atan(p.y, p.x);
        float a = ang / 6.2831853 * 12.0;
        float df = abs(a - floor(a + 0.5)) * 6.2831853 / 12.0 * dd;
        float marca = exp(-pow(df / 0.035, 2.0)) * smoothstep(R * 0.78, R * 0.80, dd) * (1.0 - smoothstep(R * 0.88, R * 0.90, dd));
        vec2 dir = vec2(cos(t3.z), sin(t3.z));
        float ao = dot(p, dir);
        float perp = abs(p.x * dir.y - p.y * dir.x);
        float ponteiro = step(0.15, ao) * (1.0 - smoothstep(R * 0.68, R * 0.72, ao)) * exp(-pow(perp / 0.03, 2.0));
        brilho += vec3(1.0, 0.87, 0.62) * (aro * 0.45 + marca * 0.35 + ponteiro * 0.45) * rf * janela;
    }
}

// Rastro no céu: o mais claro do que estava neste pixel um instante antes (amostras girando a direção para trás).
vec3 solNaMaoTempoRastro(vec3 cor, vec3 rel, float ceu, vec4 t2, mat4 projVista) {
    float ang = t2.w;
    if (ceu < 0.5 || abs(ang) < 1e-4) return cor;
    vec3 a = normalize(t2.xyz);
    vec3 r = normalize(rel);
    vec3 acc = cor;
    for (int i = 1; i <= 32; i++) {
        float f = float(i) / 32.0;
        float th = ang * f;
        float cs = cos(th), sn = sin(th);
        vec3 v = r * cs + cross(a, r) * sn + a * dot(a, r) * (1.0 - cs);
        vec4 clip = projVista * vec4(v * 100.0, 1.0);
        if (clip.w <= 0.0) break;
        vec2 uv = clip.xy / clip.w * 0.5 + 0.5;
        if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) break;
        if (profJar(uv) < 1.0) continue;
        vec3 s = lerCor(uv);
        // puxa para o mais claro que passou por aqui, só o que é bem mais claro que o fundo (sol no azul, lua e
        // estrelas no preto): nuvens e aurora, pouco mais claras que o céu em volta, não borram
        float w = (1.0 - f) * (1.0 - f) * 0.8;
        float k = smoothstep(0.12, 0.45, dot(s - cor, vec3(0.299, 0.587, 0.114)));
        acc = max(acc, mix(cor, max(s, cor), w * k));
    }
    return acc;
}

// Sépia leve da volta (e um pouco de vinheta); câmera lenta (t4.w): dessaturação leve puxada para o azul e vinheta.
vec3 solNaMaoTempoSepia(vec3 cor, vec2 uv, vec4 t3, vec4 t4) {
    float k = t4.w;
    if (k > 0.0) {
        float lk = dot(cor, vec3(0.299, 0.587, 0.114));
        vec3 frio = mix(cor, vec3(lk), 0.42) * vec3(0.86, 0.95, 1.10) + vec3(0.0, 0.004, 0.018);
        // o que é quente e claro (fogo, brasas, núcleo da explosão lenta) escapa do frio: destaca no mundo lento
        float quente = smoothstep(0.18, 0.50, cor.r - cor.b) * smoothstep(0.35, 0.75, cor.r);
        cor = mix(cor, frio, k * (1.0 - 0.85 * quente));
        float vk = 1.0 - smoothstep(0.30, 0.92, length((uv - 0.5) * vec2(1.15, 1.0)));
        cor *= mix(1.0, 0.70 + 0.30 * vk, k);
    }
    float s = t3.x;
    if (s <= 0.0) return cor;
    float l = dot(cor, vec3(0.299, 0.587, 0.114));
    vec3 sep = vec3(l * 1.07 + 0.02, l * 0.92 + 0.01, l * 0.70);
    vec3 m = mix(cor, sep, 0.65 * s);
    float vin = 1.0 - smoothstep(0.35, 0.85, length(uv - 0.5));
    return m * mix(1.0, 0.84 + 0.16 * vin, s);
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
    vec4 nevoa;
    solNaMaoRealidadeAplicar(rel, ceu, Real, Real2, Real3, tempo, tela, desvio, brilho, nevoa);
    solNaMaoTempoAplicar(rel, ceu, texCoord, Tempo1, Tempo3, Tempo4, tela, desvio, brilho);

    vec2 uv = clamp(texCoord + desvio, vec2(0.0), vec2(1.0));
    vec3 anel;
    solNaMaoLenteAplicar(uv, anel, Lente, LenteCor, tempo, tela.x / tela.y);
    vec3 cor = lerCor(uv);
    cor = solNaMaoTempoRastro(cor, rel, ceu, Tempo2, ProjVista);
    cor = mix(cor, poeira.rgb, poeira.a) + brilho;
    cor = mix(cor, nevoa.rgb, nevoa.a) + anel;
    cor = solNaMaoTempoSepia(cor, texCoord, Tempo3, Tempo4);
    // O clarão branco do Void (`QuadrosTela.claraoCurto`).
    cor = mix(cor, vec3(1.0), clamp(Info.z, 0.0, 1.0));
    fragColor = vec4(cor, 1.0);
}
