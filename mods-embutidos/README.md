# Mods embutidos (Starling Mão de Deus)

Cada pasta aqui é um mod nativo do Sunrise (`sunrise-mod.toml`, `Cargo.toml`, `src/`, `assets/`).
O workflow `android` com `embutidos: true` compila todos contra a API e o jogo deste mesmo build
(`tools/android_native_sdk.py mods`) e põe o resultado no APK (`assets/embutidos.zip`). O app instala
na pasta `native-libs` ao começar (`native_builds.rs` `instalar_embutidos`): os mods já vêm prontos,
sem a loja, e podem usar o que este fork acrescenta à API.

Para pôr um mod novo: uma pasta nova com o código dele e um build novo do APK.
