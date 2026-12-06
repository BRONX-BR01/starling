#!/usr/bin/env python3
"""Monta o jogo de PC do teste: copia mods-embutidos/hand_of_god para crates/starling-hog-mod (com a
dependência da API apontando para a deste repositório), põe os dois crates no workspace e, depois do
build (`--pacote BIN`), monta a pasta `sunrise-native-mods/hand_of_god` ao lado do executável.

    python3 testes/hog/montar.py            # antes do cargo build
    python3 testes/hog/montar.py --pacote target/fast/starling-hog-teste PASTA
"""
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MOD = ROOT / "mods-embutidos/hand_of_god"
COPIA = ROOT / "crates/starling-hog-mod"


def crates():
    if COPIA.exists():
        shutil.rmtree(COPIA)
    shutil.copytree(MOD, COPIA, ignore=shutil.ignore_patterns(".sunrise", "target", "Cargo.lock"))
    cargo = (COPIA / "Cargo.toml").read_text()
    cargo = re.sub(r'sunrise-mod-api\s*=\s*\{[^}]*\}', 'sunrise-mod-api = { path = "../sunrise-mod-api" }', cargo)
    cargo = cargo.replace('edition = "2024"', 'edition.workspace = true')
    (COPIA / "Cargo.toml").write_text(cargo)
    raiz = ROOT / "Cargo.toml"
    texto = raiz.read_text()
    if '"crates/starling-hog-teste"' not in texto:
        texto = texto.replace("members = [\n", 'members = [\n    "crates/starling-hog-teste",\n    "crates/starling-hog-mod",\n', 1)
        raiz.write_text(texto)
    print("montar: crates/starling-hog-mod e o workspace prontos")


def manifesto_sem_mixins(texto: str) -> str:
    """O jogo de teste não aplica os mixins: as linhas [[native.mixin]] saem do manifesto."""
    saida, pular = [], False
    for linha in texto.splitlines():
        if linha.strip().startswith("[["):
            pular = linha.strip().startswith("[[native.mixin")
        elif linha.strip().startswith("["):
            pular = False
        if not pular:
            saida.append(linha)
    return "\n".join(saida) + "\n"


def pacote(binario: Path, pasta: Path):
    pasta.mkdir(parents=True, exist_ok=True)
    shutil.copy2(binario, pasta / "sunrise-client")
    p = pasta / "sunrise-native-mods/hand_of_god"
    if p.exists():
        shutil.rmtree(p)
    (p / "src").mkdir(parents=True)
    (p / "sunrise-mod.toml").write_text(manifesto_sem_mixins((MOD / "sunrise-mod.toml").read_text()))
    (p / "Cargo.toml").write_text("[package]\nname = 'mod-hand_of_god'\nversion = '0.1.0'\n")
    (p / "src/lib.rs").write_text("// Embutido no executável.\n")
    shutil.copytree(MOD / "assets", p / "assets")
    print(f"montar: jogo de teste em {pasta}")


if __name__ == "__main__":
    if len(sys.argv) >= 4 and sys.argv[1] == "--pacote":
        pacote(Path(sys.argv[2]), Path(sys.argv[3]))
    else:
        crates()
