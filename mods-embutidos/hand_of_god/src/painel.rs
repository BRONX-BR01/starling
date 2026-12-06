//! O menu de habilidades (`Painel`, `PainelTela`, `Selecao`, `Progresso`, `Icones`): a roda
//! de poderes e combinações, a compra com níveis de XP e o HUD do poder no canto.
use crate::comum::Poder;
use crate::rede;
use mod_api::{ClientHost, DrawContext};
use std::sync::{LazyLock, Mutex};

pub const MOD_ID: &str = "hand_of_god";

// ---- Icones ----------------------------------------------------------------------------------

fn icone(p: Poder) -> [&'static str; 12] {
    match p {
        Poder::Nenhum => ["....####....", "..##....##..", ".#........#.", ".#.......##.", "#.......#..#", "#......#...#", "#.....#....#", "#....#.....#", ".#..#.....#.", ".##.......#.", "..##....##..", "....####...."],
        Poder::Celeste => [".....##.....", ".#...##...#.", "..#......#..", "....####....", "...##++##...", "##.#++++#.##", "##.#++++#.##", "...##++##...", "....####....", "..#......#..", ".#...##...#.", ".....##....."],
        Poder::Temporal => ["############", ".#........#.", ".#++++++++#.", "..#++++++#..", "...#++++#...", "....#++#....", "....#..#....", "...#....#...", "..#..++..#..", ".#.++++++.#.", ".#++++++++#.", "############"],
        Poder::Realidade => ["....####....", "..##+..+##..", ".#+..++..+#.", ".#..+..+..#.", "#..+....+..#", "#++++++++++#", "#..+....+..#", "#...+..+...#", ".#...++...#.", ".#...++...#.", "..##....##..", "....####...."],
        Poder::Materia => ["#####.......", "#####+..+...", "#####...+.+.", "####+.+.....", "###+.+..+..+", "##+.+.+.....", "#+.+....+...", "+.+..+....+.", ".+.+..+.....", "+.+.....+...", ".+..+.....+.", "+.......+..."],
        Poder::Telecinese => ["...#.#.#....", "...#.#.#.#..", "...#.#.#.#..", "...#######..", "#..#######..", ".#.#######..", "..########..", "...######...", "...######...", "....####....", ".++......++.", "..++++++++.."],
        Poder::Supervelocidade => ["......####..", ".....####...", "....####....", "...####.....", "..########..", ".########...", ".....####...", "....####....", "...###......", "..###.......", ".##.........", ".#.........."],
        Poder::VisaoTermica => ["............", "....####....", "..##++++##..", ".#++####++#.", "#++##..##++#", "#++##..##++#", ".#++####++#.", "..##++++##..", "....####....", "...#....#...", "..#......#..", ".#........#."],
        Poder::Void => ["....####....", "...######...", "...######...", "....####....", "..########..", ".##########.", ".##.####.##.", ".##.####.##.", "....####....", "....#..#....", "...##..##...", "...##..##..."],
        Poder::Eletrocinese => ["......####..", ".....#++#...", "....#++#....", "...#++#.....", "..#++####...", ".#+++++++#..", "..####++#...", ".....#+#....", "....#+#..#..", "...#+#..#.#.", "..#+#....#..", "..##........"],
    }
}

fn com_alfa(argb: u32, alfa: f32) -> u32 {
    let a = (((argb >> 24) & 0xFF) as f32 * alfa.clamp(0.0, 1.0)).round() as u32;
    (a << 24) | (argb & 0xFF_FFFF)
}

fn clarear(argb: u32) -> u32 {
    let (mut r, mut g, mut b) = ((argb >> 16) & 0xFF, (argb >> 8) & 0xFF, argb & 0xFF);
    r += (255 - r) * 3 / 5;
    g += (255 - g) * 3 / 5;
    b += (255 - b) * 3 / 5;
    (argb & 0xFF00_0000) | (r << 16) | (g << 8) | b
}

/// `GuiGraphics.fill(x0, y0, x1, y1)` do Java.
fn ret(d: &mut dyn DrawContext, x0: f32, y0: f32, x1: f32, y1: f32, cor: u32) {
    if x1 > x0 && y1 > y0 {
        d.fill([x0, y0, x1 - x0, y1 - y0], cor);
    }
}

pub fn desenhar_icone(d: &mut dyn DrawContext, p: Poder, x: f32, y: f32, px: f32, alfa: f32, cinza: bool) {
    let base = if cinza { 0xFF5C5C60 } else { p.cor() };
    let cor = com_alfa(base, alfa);
    let clara = com_alfa(if cinza { 0xFF8A8A90 } else { clarear(base) }, alfa);
    for (j, linha) in icone(p).iter().enumerate() {
        for (i, c) in linha.chars().enumerate() {
            if c == '.' {
                continue;
            }
            let (x0, y0) = (x + i as f32 * px, y + j as f32 * px);
            ret(d, x0, y0, x0 + px, y0 + px, if c == '#' { cor } else { clara });
        }
    }
}

fn cadeado(d: &mut dyn DrawContext, x: f32, y: f32, px: f32) {
    let (c, s) = (0xFFE8D7B0u32, 0xFF202318u32);
    ret(d, x + px, y, x + 6.0 * px, y + px, c);
    ret(d, x + px, y, x + 2.0 * px, y + 4.0 * px, c);
    ret(d, x + 5.0 * px, y, x + 6.0 * px, y + 4.0 * px, c);
    ret(d, x, y + 3.0 * px, x + 7.0 * px, y + 8.0 * px, c);
    ret(d, x + 3.0 * px, y + 5.0 * px, x + 4.0 * px, y + 7.0 * px, s);
}

fn disco(d: &mut dyn DrawContext, cx: f32, cy: f32, r: i32, cor: u32) {
    for dy in -r..=r {
        let dx = ((r * r - dy * dy) as f32).sqrt().floor();
        ret(d, cx - dx, cy + dy as f32, cx + dx + 1.0, cy + dy as f32 + 1.0, cor);
    }
}

// ---- Selecao e Progresso ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combinacao {
    pub a: Poder,
    pub b: Poder,
    pub pronta: bool,
}

pub const VELOCISTA: Combinacao = Combinacao {
    a: Poder::Temporal,
    b: Poder::Supervelocidade,
    pronta: true,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Aba {
    Poderes,
    Combinacoes,
}

#[derive(Clone, Copy, PartialEq)]
enum Opcao {
    Poder(Poder),
    Combinacao(Combinacao),
    Nova,
}

/// O que um clique pediu e o tick faz (os cliques chegam com o host só de leitura).
pub enum Pedido {
    Fechar,
    Avisar,
    Comprar(Poder),
}

pub struct Estado {
    poder: Poder,
    combinacao: Option<Combinacao>,
    salvas: Vec<Combinacao>,
    carregada: bool,
    comprados: u32,
    total: bool,
    criativo_libera: bool,
    recebido: bool,
    custo: i32,
    aba: Aba,
    editando: bool,
    novo_a: Option<Poder>,
    aviso: Option<(String, u32)>,
    pedidos: Vec<Pedido>,
    pegar_aberto: bool,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| {
    Mutex::new(Estado {
        poder: Poder::Nenhum,
        combinacao: None,
        salvas: Vec::new(),
        carregada: false,
        comprados: 0,
        total: false,
        criativo_libera: true,
        recebido: false,
        custo: 30,
        aba: Aba::Poderes,
        editando: false,
        novo_a: None,
        aviso: None,
        pedidos: Vec::new(),
        pegar_aberto: false,
    })
});

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn arquivo(host: &dyn ClientHost) -> Option<std::path::PathBuf> {
    Some(host.config_dir().join("hand_of_god-painel.txt"))
}

/// `Selecao.carregar`: a escolha e as combinações ficam salvas como `config/hand_of_god-painel.txt`.
fn carregar(host: &dyn ClientHost, e: &mut Estado) {
    if e.carregada {
        return;
    }
    e.carregada = true;
    let Some(caminho) = arquivo(host) else { return };
    let Ok(texto) = std::fs::read_to_string(caminho) else { return };
    let mut sel = String::from("poder:nenhum");
    for linha in texto.lines() {
        let linha = linha.trim();
        if let Some(v) = linha.strip_prefix("selecao=") {
            sel = v.to_owned();
        } else if let Some(v) = linha.strip_prefix("combinacao=") {
            let mut p = v.split('+');
            if let (Some(a), Some(b)) = (p.next().and_then(Poder::por_chave), p.next().and_then(Poder::por_chave))
                && a != b
                && a != Poder::Nenhum
                && b != Poder::Nenhum
                && e.salvas.len() < 4
            {
                e.salvas.push(Combinacao { a, b, pronta: false });
            }
        }
    }
    if let Some(p) = sel.strip_prefix("poder:") {
        e.poder = Poder::por_chave(p).unwrap_or(Poder::Nenhum);
    } else if let Some(i) = sel.strip_prefix("combinacao:").and_then(|s| s.trim().parse::<usize>().ok()) {
        e.combinacao = combinacoes(e).get(i).copied();
    }
}

fn salvar(host: &dyn ClientHost, e: &Estado) {
    let Some(caminho) = arquivo(host) else { return };
    let sel = match e.combinacao {
        Some(c) => format!("combinacao:{}", combinacoes(e).iter().position(|x| *x == c).unwrap_or(0)),
        None => format!("poder:{}", e.poder.chave()),
    };
    let mut t = format!("selecao={sel}\n");
    for c in &e.salvas {
        t.push_str(&format!("combinacao={}+{}\n", c.a.chave(), c.b.chave()));
    }
    let _ = std::fs::write(caminho, t);
}

fn combinacoes(e: &Estado) -> Vec<Combinacao> {
    let mut l = vec![VELOCISTA];
    l.extend(e.salvas.iter().copied());
    l
}

/// `Progresso.liberado`.
fn liberado_em(host: &dyn ClientHost, e: &Estado, p: Poder) -> bool {
    if p == Poder::Nenhum {
        return true;
    }
    if !e.recebido {
        return false;
    }
    if e.total {
        return true;
    }
    if e.criativo_libera && host.local_player().and_then(|p| p.is_creative(host)).unwrap_or(false) {
        return true;
    }
    e.comprados & (1 << p.indice()) != 0
}

/// `Selecao.escolhido`: o poder está na escolha atual (sozinho ou numa combinação) e liberado.
pub fn escolhido(host: &dyn ClientHost, p: Poder) -> bool {
    let mut e = estado();
    carregar(host, &mut e);
    let sim = match e.combinacao {
        Some(c) => c.a == p || c.b == p,
        None => e.poder == p,
    };
    sim && liberado_em(host, &e, p)
}

/// Para o registro de toques: a escolha e o estado da progressão.
pub fn diagnostico(host: &dyn ClientHost) -> String {
    let e = estado();
    let criativo = host.local_player().and_then(|p| p.is_creative(host));
    format!(
        "painel: poder {}, combinação {}, recebido {}, total {}, criativo libera {}, criativo {:?}, comprados {:#x}",
        e.poder.chave(),
        e.combinacao.is_some(),
        e.recebido,
        e.total,
        e.criativo_libera,
        criativo,
        e.comprados
    )
}

/// A escolha para mandar ao servidor (`Selecao.avisarServidor`).
pub fn escolha(host: &dyn ClientHost) -> (Poder, Poder) {
    let mut e = estado();
    carregar(host, &mut e);
    match e.combinacao {
        Some(c) => (c.a, c.b),
        None => (e.poder, Poder::Nenhum),
    }
}

pub fn receber(d: rede::Desbloqueios) {
    let mut e = estado();
    e.comprados = d.comprados;
    e.total = d.total;
    e.criativo_libera = d.criativo_libera;
    e.custo = d.custo;
    // Ao entrar no mundo (o servidor manda os desbloqueios no login), o servidor fica sabendo
    // do poder escolhido, como `Selecao.avisarServidor` no `LoggingIn` do jar.
    if !e.recebido {
        e.pedidos.push(Pedido::Avisar);
    }
    e.recebido = true;
}

pub fn sair_do_mundo() {
    let mut e = estado();
    e.comprados = 0;
    e.total = false;
    e.recebido = false;
}

// ---- A tela ----------------------------------------------------------------------------------

struct Layout {
    w: f32,
    h: f32,
    cx: f32,
    cy: f32,
    raio: i32,
    raio_opcao: i32,
    col_esq_x: f32,
    col_dir_x: f32,
    col_dir_l: f32,
    aba_poderes: [f32; 4],
    aba_combinacoes: [f32; 4],
    perfis: [[f32; 4]; 3],
    trava: [f32; 4],
}

fn layout(w: f32, h: f32) -> Layout {
    let cx = (w / 2.0).floor();
    let cy = (h / 2.0).floor() + 6.0;
    let raio = (((h - 96.0) / 2.0) as i32 - 12).clamp(40, 84);
    let raio_opcao = (raio / 4).clamp(11, 16);
    let col_dir_x = cx + (raio + raio_opcao + 14) as f32;
    let aba_y = cy - (raio + raio_opcao + 22) as f32;
    let mut by = cy - 30.0;
    let mut perfis = [[0.0; 4]; 3];
    for p in perfis.iter_mut() {
        *p = [8.0, by, 70.0, 14.0];
        by += 17.0;
    }
    Layout {
        w,
        h,
        cx,
        cy,
        raio,
        raio_opcao,
        col_esq_x: 8.0,
        col_dir_x,
        col_dir_l: (w - col_dir_x - 8.0).max(80.0),
        aba_poderes: [cx - 92.0, aba_y, 88.0, 14.0],
        aba_combinacoes: [cx + 4.0, aba_y, 88.0, 14.0],
        perfis,
        trava: [8.0, by + 18.0, 70.0, 14.0],
    }
}

fn dentro(b: [f32; 4], mx: f32, my: f32) -> bool {
    mx >= b[0] && mx < b[0] + b[2] && my >= b[1] && my < b[1] + b[3]
}

fn opcoes(e: &Estado) -> Vec<Opcao> {
    if e.aba == Aba::Poderes || e.editando {
        return Poder::TODOS
            .iter()
            .filter(|p| !(e.editando && **p == Poder::Nenhum))
            .map(|p| Opcao::Poder(*p))
            .collect();
    }
    let mut l: Vec<Opcao> = combinacoes(e).into_iter().map(Opcao::Combinacao).collect();
    if combinacoes(e).len() - 1 < 4 {
        l.push(Opcao::Nova);
    }
    l
}

fn sob(l: &Layout, mx: f32, my: f32, n: usize) -> i32 {
    let (dx, dy) = (mx - l.cx, my - l.cy);
    let d = (dx * dx + dy * dy).sqrt();
    if d < (l.raio - l.raio_opcao - 6) as f32 {
        return -2;
    }
    if d > (l.raio + l.raio_opcao + 10) as f32 {
        return -1;
    }
    let ang = (dy.atan2(dx).to_degrees() + 90.0).rem_euclid(360.0);
    let fatia = 360.0 / n as f32;
    (((ang + fatia / 2.0) / fatia).floor() as i32).rem_euclid(n as i32)
}

fn centro(l: &Layout, i: usize, n: usize) -> (f32, f32) {
    let a = (-90.0 + 360.0 * i as f32 / n as f32).to_radians();
    ((l.cx + (a.cos() * l.raio as f32).round()), (l.cy + (a.sin() * l.raio as f32).round()))
}

fn tr(host: &dyn ClientHost, chave: &str) -> String {
    host.translate(chave).unwrap_or_else(|| chave.to_owned())
}

fn tr_args(host: &dyn ClientHost, chave: &str, args: &[&str]) -> String {
    let mut s = tr(host, chave);
    for (i, a) in args.iter().enumerate() {
        s = s.replacen(&format!("%{}$s", i + 1), a, 1);
    }
    for a in args {
        s = s.replacen("%s", a, 1);
    }
    s
}

pub fn nome_poder(host: &dyn ClientHost, p: Poder) -> String {
    tr(host, &format!("poder.hand_of_god.{}", p.chave()))
}

fn nome_combinacao(host: &dyn ClientHost, c: Combinacao) -> String {
    if c.pronta {
        tr(host, "combinacao.hand_of_god.velocista")
    } else {
        tr_args(host, "combinacao.hand_of_god.par", &[&nome_poder(host, c.a), &nome_poder(host, c.b)])
    }
}

/// `Font.split`: quebra o texto em linhas de até `largura` pixels.
fn quebrar(d: &dyn DrawContext, t: &str, largura: f32) -> Vec<String> {
    let mut linhas = Vec::new();
    let mut atual = String::new();
    for palavra in t.split(' ') {
        let teste = if atual.is_empty() { palavra.to_owned() } else { format!("{atual} {palavra}") };
        if d.text_width(&teste) > largura.max(30.0) && !atual.is_empty() {
            linhas.push(std::mem::replace(&mut atual, palavra.to_owned()));
        } else {
            atual = teste;
        }
    }
    if !atual.is_empty() {
        linhas.push(atual);
    }
    linhas
}

fn texto(d: &mut dyn DrawContext, t: &str, x: f32, mut y: f32, largura: f32, cor: u32, centrado: bool) -> f32 {
    for s in quebrar(d, t, largura) {
        let xx = if centrado { x - (d.text_width(&s) / 2.0).floor() } else { x };
        d.text(&s, [xx, y], cor, false);
        y += 10.0;
    }
    y
}

fn centrado(d: &mut dyn DrawContext, t: &str, x: f32, y: f32, cor: u32) {
    let w = d.text_width(t);
    d.text(t, [x - (w / 2.0).floor(), y], cor, true);
}

/// As linhas de controles de cada poder (`Teclas.linhas`).
fn linhas_teclas(host: &dyn ClientHost, p: Poder) -> Vec<String> {
    let amarelo = |s: &str| format!("§e{s}§r");
    let shift = amarelo("Shift");
    let base = format!("poder.hand_of_god.{}.tecla.", p.chave());
    let tecla = match p {
        Poder::Celeste => "U",
        Poder::Telecinese => "U/Z",
        Poder::Materia => "U/V",
        Poder::VisaoTermica => "U/B",
        Poder::Supervelocidade => "U/X",
        Poder::Void => "U/N",
        Poder::Temporal => "U/H",
        Poder::Realidade => "U/Y",
        Poder::Eletrocinese => "U/J",
        Poder::Nenhum => return Vec::new(),
        _ => "?",
    };
    match p {
        Poder::Telecinese => vec![
            tr_args(host, &format!("{base}1"), &[&amarelo(tecla), &shift]),
            tr_args(host, &format!("{base}2"), &[&amarelo(tecla), &shift, &amarelo("Botão esquerdo"), &amarelo("Botão direito")]),
        ],
        _ => {
            let mut l = Vec::new();
            for i in 1..=3 {
                let chave = format!("{base}{i}");
                if host.translate(&chave).is_some() {
                    l.push(tr_args(host, &chave, &[&amarelo(tecla), &shift]));
                }
            }
            l
        }
    }
}

fn ativa(e: &Estado, o: Opcao) -> bool {
    if e.editando {
        return matches!(o, Opcao::Poder(p) if Some(p) == e.novo_a);
    }
    match o {
        Opcao::Poder(p) => e.combinacao.is_none() && e.poder == p,
        Opcao::Combinacao(c) => e.combinacao == Some(c),
        Opcao::Nova => false,
    }
}

fn bloqueada(host: &dyn ClientHost, e: &Estado, o: Opcao) -> bool {
    match o {
        Opcao::Poder(p) => !liberado_em(host, e, p),
        Opcao::Combinacao(c) => !(liberado_em(host, e, c.a) && liberado_em(host, e, c.b)),
        Opcao::Nova => false,
    }
}

/// `PainelTela.render`.
pub fn render(host: &dyn ClientHost, d: &mut dyn DrawContext, mouse: [f32; 2]) {
    let mut e = estado();
    carregar(host, &mut e);
    let [w, h] = d.size();
    let l = layout(w, h);
    let (mx, my) = (mouse[0], mouse[1]);
    ret(d, 0.0, 0.0, w, h, 0x66000000);
    let ops = opcoes(&e);
    let n = ops.len();
    let hover = sob(&l, mx, my, n);
    disco(d, l.cx, l.cy, l.raio + l.raio_opcao + 8, 0x70101018);
    disco(d, l.cx, l.cy, l.raio - l.raio_opcao - 6, 0x90101018);
    let editando = e.editando;
    aba(host, d, l.aba_poderes, "painel.hand_of_god.aba_poderes", e.aba == Aba::Poderes && !editando, mx, my);
    aba(host, d, l.aba_combinacoes, "painel.hand_of_god.aba_combinacoes", e.aba == Aba::Combinacoes || editando, mx, my);
    for (i, o) in ops.iter().enumerate() {
        let (cx, cy) = centro(&l, i, n);
        let hv = i as i32 == hover;
        let at = ativa(&e, *o);
        let bloq = bloqueada(host, &e, *o);
        let r = l.raio_opcao + if hv { 2 } else { 0 };
        let cor = if bloq {
            0xFF6A6A70
        } else {
            match o {
                Opcao::Poder(p) => p.cor(),
                Opcao::Combinacao(c) => c.a.cor(),
                Opcao::Nova => 0xFFCCCCCC,
            }
        };
        if at {
            disco(d, cx, cy, r + 2, cor);
        }
        let fundo = match (bloq, hv) {
            (true, true) => 0xE0281828,
            (true, false) => 0xC0141414,
            (false, true) => 0xE0302040,
            (false, false) => 0xC0181820,
        };
        disco(d, cx, cy, r, fundo);
        let px = if r >= 15 { 2.0 } else { 1.0 };
        let lado = 12.0 * px;
        match o {
            Opcao::Poder(p) => desenhar_icone(d, *p, cx - lado / 2.0, cy - lado / 2.0, px, if bloq { 0.8 } else { 1.0 }, bloq),
            Opcao::Combinacao(c) => {
                desenhar_icone(d, c.a, cx - 12.0, cy - 8.0, 1.0, 1.0, !liberado_em(host, &e, c.a));
                desenhar_icone(d, c.b, cx, cy - 4.0, 1.0, 1.0, !liberado_em(host, &e, c.b));
            }
            Opcao::Nova => centrado(d, "+", cx, cy - 4.0, 0xFFE8D7B0),
        }
        if bloq {
            cadeado(d, cx + r as f32 - 8.0, cy + r as f32 - 9.0, 1.0);
        }
    }
    let meio = if editando {
        tr(host, if e.novo_a.is_none() { "painel.hand_of_god.escolha_a" } else { "painel.hand_of_god.escolha_b" })
    } else {
        tr_args(host, "painel.hand_of_god.esc_fechar", &["§eBotão do meio§r"])
    };
    texto(d, &meio, l.cx, l.cy - 4.0, ((l.raio - l.raio_opcao - 8) * 2) as f32, 0xFFB8B0A0, true);
    let info_op = if hover >= 0 { ops.get(hover as usize).copied() } else { None };
    info(host, &e, d, &l, info_op);
    perfil(host, d, &l, mx, my);
    if let Some((aviso, cor)) = &e.aviso {
        centrado(d, aviso, l.cx, l.cy + (l.raio + l.raio_opcao + 12) as f32, *cor);
    }
    let cred = tr(host, "hand_of_god.criado_por");
    let cw = d.text_width(&cred);
    d.text(&cred, [l.w - cw - 6.0, l.h - 12.0], 0x80B0A898, false);
}

fn aba(host: &dyn ClientHost, d: &mut dyn DrawContext, b: [f32; 4], chave: &str, ativa_aba: bool, mx: f32, my: f32) {
    let h = dentro(b, mx, my);
    ret(d, b[0], b[1], b[0] + b[2], b[1] + b[3], if ativa_aba { 0xC0403028 } else if h { 0xA0302020 } else { 0x80181820 });
    if ativa_aba {
        ret(d, b[0], b[1] + b[3] - 1.0, b[0] + b[2], b[1] + b[3], 0xFFE8D7B0);
    }
    centrado(d, &tr(host, chave), b[0] + b[2] / 2.0, b[1] + 3.0, if ativa_aba { 0xFFF2E6C8 } else { 0xFFA89F90 });
}

fn info(host: &dyn ClientHost, e: &Estado, d: &mut dyn DrawContext, l: &Layout, o: Option<Opcao>) {
    let x = l.col_dir_x;
    let mut y = l.cy - l.raio as f32;
    let lg = l.col_dir_l;
    let cinza = 0xFF8A8A78;
    let Some(o) = o else {
        d.text(&tr(host, "painel.hand_of_god.atual"), [x, y], cinza, false);
        let atual = texto_hud(host, e).unwrap_or_else(|| nome_poder(host, Poder::Nenhum));
        d.text(&atual, [x, y + 11.0], 0xFFE8D7B0, false);
        return;
    };
    match o {
        Opcao::Nova => {
            d.text(&tr(host, "painel.hand_of_god.nova"), [x, y], 0xFFE8D7B0, false);
            texto(d, &tr(host, "painel.hand_of_god.nova.desc"), x, y + 13.0, lg, 0xFFB0A898, false);
        }
        Opcao::Combinacao(c) => {
            let bloq = !(liberado_em(host, e, c.a) && liberado_em(host, e, c.b));
            d.text(&format!("§l{}", nome_combinacao(host, c)), [x, y], if bloq { 0xFF8A8A90 } else { c.a.cor() }, false);
            y += 14.0;
            if bloq {
                y = texto(d, &tr(host, "painel.hand_of_god.combinacao_bloqueada"), x, y, lg, 0xFFFF8A65, false) + 4.0;
            }
            for p in [c.a, c.b] {
                y = texto(d, &nome_poder(host, p), x, y + 2.0, lg, if liberado_em(host, e, p) { p.cor() } else { 0xFF8A8A90 }, false);
                for t in linhas_teclas(host, p) {
                    y = texto(d, &format!("• {t}"), x, y + 1.0, lg, 0xFFD8D0C0, false);
                }
            }
            if !c.pronta {
                texto(d, &tr(host, "painel.hand_of_god.apagar"), x, y + 6.0, lg, 0xFF808868, false);
            }
        }
        Opcao::Poder(p) => {
            let bloq = !liberado_em(host, e, p);
            d.text(&format!("§l{}", nome_poder(host, p)), [x, y], if bloq { 0xFF8A8A90 } else { p.cor() }, false);
            y += 14.0;
            if bloq {
                let nivel = host
                    .local_player()
                    .and_then(|p| p.experience(host))
                    .map_or(0, |x| x.level);
                y = texto(d, &tr_args(host, "painel.hand_of_god.desbloquear", &[&e.custo.to_string()]), x, y, lg, 0xFFF2C14E, false);
                let (t, cor) = if nivel >= e.custo {
                    (tr(host, "painel.hand_of_god.clique_desbloquear"), 0xFFB0A898)
                } else {
                    (tr_args(host, "painel.hand_of_god.faltam", &[&(e.custo - nivel).to_string()]), 0xFFFF8A65)
                };
                y = texto(d, &t, x, y, lg, cor, false) + 4.0;
            }
            y = texto(d, &tr(host, &format!("poder.hand_of_god.{}.desc", p.chave())), x, y, lg, 0xFFB0A898, false);
            if p == Poder::Nenhum {
                return;
            }
            if !p.portado() {
                y = texto(d, "§6Ainda não portado para o Starling: vem num próximo lote.", x, y + 4.0, lg, 0xFFF2C14E, false);
            }
            y = texto(d, &tr(host, "painel.hand_of_god.controles"), x, y + 6.0, lg, cinza, false);
            for t in linhas_teclas(host, p) {
                y = texto(d, &format!("• {t}"), x, y + 1.0, lg, 0xFFD8D0C0, false);
            }
        }
    }
}

fn perfil(host: &dyn ClientHost, d: &mut dyn DrawContext, l: &Layout, mx: f32, my: f32) {
    let cinza = 0xFF8A8A78;
    d.text(&tr(host, "painel.hand_of_god.desempenho"), [l.col_esq_x, l.cy - 44.0], cinza, false);
    let atual = perfil_atual();
    for (i, b) in l.perfis.iter().enumerate() {
        let at = i == atual;
        let h = dentro(*b, mx, my);
        ret(d, b[0], b[1], b[0] + b[2], b[1] + b[3], if at { 0xC0403028 } else if h { 0xA0302020 } else { 0x80181820 });
        let nome = ["low", "medium", "high"][i];
        d.text(&tr(host, &format!("painel.hand_of_god.perfil.{nome}")), [b[0] + 5.0, b[1] + 3.0], if at { 0xFFF2E6C8 } else { 0xFFA89F90 }, false);
    }
    let b = l.trava;
    let trava = TRAVA.load(std::sync::atomic::Ordering::Relaxed);
    let h = dentro(b, mx, my);
    ret(d, b[0], b[1], b[0] + 9.0, b[1] + 9.0, if h { 0xFF709058 } else { 0xFF484838 });
    if trava {
        ret(d, b[0] + 2.0, b[1] + 2.0, b[0] + 7.0, b[1] + 7.0, 0xFFF2E6C8);
    }
    texto(d, &tr(host, "painel.hand_of_god.travar_destruicao"), b[0] + 13.0, b[1], (l.cx - (l.raio + l.raio_opcao + 30) as f32).max(60.0), 0xFFB0A898, false);
}

static PERFIL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(2);
static TRAVA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// O perfil de desempenho (`Config.PERFIL_CLIENTE`): 0 LOW, 1 MEDIUM, 2 HIGH.
pub fn perfil_atual() -> usize {
    PERFIL.load(std::sync::atomic::Ordering::Relaxed)
}

fn texto_hud(host: &dyn ClientHost, e: &Estado) -> Option<String> {
    match e.combinacao {
        Some(c) => (liberado_em(host, e, c.a) && liberado_em(host, e, c.b)).then(|| nome_combinacao(host, c)),
        None => (e.poder != Poder::Nenhum && liberado_em(host, e, e.poder)).then(|| nome_poder(host, e.poder)),
    }
}

/// `PainelTela.mouseClicked`: só decide; o que precisa mandar pacote vai para o tick.
pub fn clique(host: &dyn ClientHost, mouse: [f32; 2], botao: i32, tamanho: [f32; 2]) -> bool {
    let mut e = estado();
    carregar(host, &mut e);
    let l = layout(tamanho[0], tamanho[1]);
    let (mx, my) = (mouse[0], mouse[1]);
    if botao == 2 {
        e.pedidos.push(Pedido::Fechar);
        return true;
    }
    if botao == 0 && dentro(l.aba_poderes, mx, my) {
        e.aba = Aba::Poderes;
        e.editando = false;
        return true;
    }
    if botao == 0 && dentro(l.aba_combinacoes, mx, my) {
        e.aba = Aba::Combinacoes;
        e.editando = false;
        return true;
    }
    for (i, b) in l.perfis.iter().enumerate() {
        if botao == 0 && dentro(*b, mx, my) {
            PERFIL.store(i, std::sync::atomic::Ordering::Relaxed);
            return true;
        }
    }
    if botao == 0 && dentro(l.trava, mx, my) {
        TRAVA.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
        return true;
    }
    let ops = opcoes(&e);
    let i = sob(&l, mx, my, ops.len());
    if i < 0 {
        return false;
    }
    let o = ops[i as usize];
    if botao == 1 {
        if let Opcao::Combinacao(c) = o
            && !c.pronta
        {
            e.salvas.retain(|x| *x != c);
            if e.combinacao == Some(c) {
                e.combinacao = None;
                e.poder = Poder::Nenhum;
            }
            salvar(host, &e);
            e.pedidos.push(Pedido::Avisar);
            return true;
        }
        return false;
    }
    if botao != 0 {
        return false;
    }
    ativar(host, &mut e, o);
    true
}

/// `PainelTela.ativar`.
fn ativar(host: &dyn ClientHost, e: &mut Estado, o: Opcao) {
    e.aviso = None;
    if let Opcao::Poder(p) = o
        && !liberado_em(host, e, p)
    {
        let nivel = host.local_player().and_then(|p| p.experience(host)).map_or(0, |x| x.level);
        if nivel < e.custo {
            e.aviso = Some((tr_args(host, "painel.hand_of_god.faltam", &[&(e.custo - nivel).to_string()]), 0xFFFF8A65));
            return;
        }
        e.pedidos.push(Pedido::Comprar(p));
        e.aviso = Some((tr_args(host, "painel.hand_of_god.desbloqueando", &[&nome_poder(host, p)]), 0xFFFF8A65));
        return;
    }
    if let Opcao::Combinacao(c) = o
        && !(liberado_em(host, e, c.a) && liberado_em(host, e, c.b))
    {
        e.aviso = Some((tr(host, "painel.hand_of_god.combinacao_bloqueada"), 0xFFFF8A65));
        return;
    }
    if e.editando {
        let Opcao::Poder(p) = o else { return };
        let Some(a) = e.novo_a else {
            e.novo_a = Some(p);
            return;
        };
        if p == a {
            return;
        }
        let nova = Combinacao { a, b: p, pronta: false };
        let ok = e.salvas.len() < 4 && !combinacoes(e).iter().any(|c| c.a == a && c.b == p);
        if ok {
            e.salvas.push(nova);
            e.combinacao = Some(nova);
            salvar(host, e);
            e.pedidos.push(Pedido::Avisar);
        } else {
            e.aviso = Some((tr(host, "painel.hand_of_god.combinacao_repetida"), 0xFFFF8A65));
        }
        e.editando = false;
        e.novo_a = None;
        e.aba = Aba::Combinacoes;
        return;
    }
    match o {
        Opcao::Nova => {
            e.editando = true;
            e.novo_a = None;
            return;
        }
        Opcao::Poder(p) => {
            e.poder = p;
            e.combinacao = None;
        }
        Opcao::Combinacao(c) => e.combinacao = Some(c),
    }
    salvar(host, e);
    e.pedidos.push(Pedido::Avisar);
    e.pedidos.push(Pedido::Fechar);
}

/// Esc com a criação de combinação aberta cancela a criação, sem fechar.
pub fn esc(host: &dyn ClientHost) -> bool {
    let _ = host;
    let mut e = estado();
    if e.editando {
        e.editando = false;
        e.novo_a = None;
        return true;
    }
    false
}

pub fn ao_fechar() {
    let mut e = estado();
    e.editando = false;
    e.novo_a = None;
    e.aviso = None;
}

/// No tick: abre o painel pela tecla e cumpre os pedidos dos cliques.
pub fn tick(host: &mut dyn ClientHost, tecla_painel: bool) {
    let aberto = host.mod_screen() == Some(MOD_ID);
    let pedidos = {
        let mut e = estado();
        let borda = tecla_painel && !e.pegar_aberto;
        e.pegar_aberto = tecla_painel;
        if borda && !aberto && host.camera_entity().is_some() {
            e.aba = Aba::Poderes;
            drop(e);
            let _ = host.mod_screen_open(MOD_ID);
            e = estado();
        }
        std::mem::take(&mut e.pedidos)
    };
    for p in pedidos {
        match p {
            Pedido::Fechar => {
                host.mod_screen_close(MOD_ID);
            }
            Pedido::Avisar => avisar_servidor(host),
            Pedido::Comprar(p) => {
                if let Some(c) = rede::canais() {
                    let _ = c.comprar.send(host, &rede::Comprar { poder: p.indice() });
                }
            }
        }
    }
}

/// Para o teste automático (`/hogpoder_<poder>`): escolhe o poder sem abrir o painel.
pub fn forcar(host: &mut dyn ClientHost, p: Poder) {
    {
        let mut e = estado();
        carregar(host, &mut e);
        e.combinacao = None;
        e.poder = p;
        salvar(host, &e);
    }
    avisar_servidor(host);
}

pub fn avisar_servidor(host: &mut dyn ClientHost) {
    let (a, b) = escolha(host);
    if let Some(c) = rede::canais() {
        let _ = c.escolha.send(host, &rede::Escolha { a: a.indice(), b: b.indice() });
    }
}

/// `Painel.hud`: o ícone e o nome do poder no canto de cima.
pub fn hud(host: &dyn ClientHost, d: &mut dyn DrawContext) {
    if host.mod_screen() == Some(MOD_ID) {
        return;
    }
    let mut e = estado();
    carregar(host, &mut e);
    let Some(nome) = texto_hud(host, &e) else { return };
    let (a, b) = match e.combinacao {
        Some(c) => (c.a, Some(c.b)),
        None => (e.poder, None),
    };
    let (x, y) = (6.0, 6.0);
    let icones = if b.is_some() { 26.0 } else { 13.0 };
    let tw = d.text_width(&nome);
    ret(d, x - 3.0, y - 3.0, x + icones + tw + 5.0, y + 12.0, 0x55000000);
    desenhar_icone(d, a, x, y - 1.0, 1.0, 0.95, false);
    if let Some(b) = b {
        desenhar_icone(d, b, x + 13.0, y - 1.0, 1.0, 0.95, false);
    }
    d.text(&nome, [x + icones + 2.0, y + 1.0], 0xFFE8D7B0, false);
}
