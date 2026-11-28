use std::path::PathBuf;

fn main() {
    let manifest =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let root = manifest.join("../..");
    println!("cargo:rustc-check-cfg=cfg(sunrise_source_staged)");
    let staged = root.join(".sunrise-source-staged");
    if staged.is_file() {
        println!("cargo:rerun-if-changed={}", staged.display());
        println!("cargo:rustc-cfg=sunrise_source_staged");
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    for path in
        sunrise_mod_api_gen::generate(&root, &out, sunrise_mod_api_gen::Target::GameplayCommon)
            .expect("generate gameplay API")
    {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}
