//! `Desbloqueios`: cada poder custa níveis de XP (30 por padrão); no criativo tudo é liberado.
//! O que o jogador comprou fica nos dados persistentes dele, como no jar
//! (`PlayerPersisted.hand_of_god.desbloqueados`; aqui a chave `hand_of_god`).
use crate::comum::Poder;
use crate::rede;
use mod_api::{Compound, JavaString, PlayerRef, ServerHost, Tag, Text};

pub const CUSTO_DESBLOQUEIO: i32 = 30;
pub const CRIATIVO_LIBERA_TUDO: bool = true;

fn dados(host: &dyn ServerHost, p: PlayerRef) -> Compound {
    match p.persistent_data(host).and_then(|c| c.get(&JavaString::from("hand_of_god"))) {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    }
}

fn int(c: &Compound, k: &str) -> i32 {
    match c.get(&JavaString::from(k)) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => *v as i32,
        _ => 0,
    }
}

pub fn comprados(host: &dyn ServerHost, p: PlayerRef) -> u32 {
    int(&dados(host, p), "desbloqueados") as u32
}

pub fn acesso_total(host: &dyn ServerHost, p: PlayerRef) -> bool {
    int(&dados(host, p), "acessoTotal") != 0
}

/// `Desbloqueios.liberado`.
pub fn liberado(host: &dyn ServerHost, p: PlayerRef, poder: Poder) -> bool {
    if poder == Poder::Nenhum || acesso_total(host, p) {
        return true;
    }
    if CRIATIVO_LIBERA_TUDO && p.is_creative(host).unwrap_or(false) {
        return true;
    }
    comprados(host, p) & (1 << poder.indice()) != 0
}

fn gravar(host: &mut dyn ServerHost, p: PlayerRef, c: Compound) {
    let _ = p.set_persistent_data_key(host, &JavaString::from("hand_of_god"), Some(&Tag::Compound(c)));
}

fn tr(chave: &str, args: Vec<Text>) -> Text {
    Text::translate(chave, args)
}

/// `Desbloqueios.comprar`.
pub fn comprar(host: &mut dyn ServerHost, p: PlayerRef, poder: Poder) {
    if poder == Poder::Nenhum {
        return;
    }
    if liberado(host, p, poder) {
        sincronizar(host, p);
        return;
    }
    let nivel = p.experience(host).map_or(0, |x| x.level);
    let nome = Text::translate(format!("poder.hand_of_god.{}", poder.chave()), vec![]);
    if nivel < CUSTO_DESBLOQUEIO {
        let _ = p.action_bar(
            host,
            tr("progressao.hand_of_god.faltam", vec![Text::literal((CUSTO_DESBLOQUEIO - nivel).to_string()), nome]),
        );
        sincronizar(host, p);
        return;
    }
    if CUSTO_DESBLOQUEIO > 0 {
        let _ = p.give_levels(host, -CUSTO_DESBLOQUEIO);
    }
    let mut d = dados(host, p);
    let novo = int(&d, "desbloqueados") | (1 << poder.indice());
    d.insert(JavaString::from("desbloqueados"), Tag::Int(novo));
    gravar(host, p, d);
    let _ = p.action_bar(
        host,
        tr("progressao.hand_of_god.desbloqueado", vec![nome, Text::literal(CUSTO_DESBLOQUEIO.to_string())]),
    );
    sincronizar(host, p);
}

/// `Desbloqueios.sincronizar`.
pub fn sincronizar(host: &mut dyn ServerHost, p: PlayerRef) {
    let msg = rede::Desbloqueios {
        comprados: comprados(host, p),
        total: acesso_total(host, p),
        criativo_libera: CRIATIVO_LIBERA_TUDO,
        custo: CUSTO_DESBLOQUEIO,
    };
    if let Some(c) = rede::canais() {
        let _ = c.desbloqueios.send(host, p, &msg);
    }
}

/// `/hog desbloquear tudo|limpar` (`Comandos`).
pub fn definir_total(host: &mut dyn ServerHost, p: PlayerRef, total: bool) {
    let mut d = dados(host, p);
    d.insert(JavaString::from("acessoTotal"), Tag::Byte(total as i8));
    gravar(host, p, d);
    sincronizar(host, p);
}

pub fn limpar(host: &mut dyn ServerHost, p: PlayerRef) {
    let mut d = dados(host, p);
    d.insert(JavaString::from("desbloqueados"), Tag::Int(0));
    gravar(host, p, d);
    sincronizar(host, p);
}
