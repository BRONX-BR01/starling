//! O jogo de PC com o Mão de Deus embutido (como o `main` gerado pelo launcher, com um mod), para o
//! teste automático do Starling (testes/hog/rodar.py). O pacote do mod (manifesto e assets) fica em
//! `sunrise-native-mods/hand_of_god` ao lado do executável; o script de teste o monta.
use mod_api::__private::native::BuiltMod;
use mod_api::{ModEntry, Side};

const BUILT: &[BuiltMod] = &[BuiltMod {
    id: "hand_of_god",
    version: env!("HOG_VERSAO"),
    side: Side::Both,
}];

fn main() {
    let startup = sunrise_client::entry::prepare();
    sunrise_mod_host::main_with(vec![ModEntry::new("hand_of_god", mod_hand_of_god::hooks())], BUILT, startup);
}
