//! A versão do mod, lida do manifesto, para o `BuiltMod` bater com o pacote ao lado do executável.
fn main() {
    let manifesto = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../starling-hog-mod/sunrise-mod.toml");
    println!("cargo:rerun-if-changed={}", manifesto.display());
    let texto = std::fs::read_to_string(&manifesto).expect("sunrise-mod.toml do Mão de Deus");
    let versao = texto
        .lines()
        .find_map(|l| l.trim().strip_prefix("version").map(|r| r.trim_start_matches([' ', '=']).trim().trim_matches('"').to_string()))
        .expect("version no manifesto");
    println!("cargo:rustc-env=HOG_VERSAO={versao}");
}
