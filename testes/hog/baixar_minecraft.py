#!/usr/bin/env python3
"""Baixa os arquivos oficiais do Minecraft fixados em research-lock.json, no layout do launcher
oficial (versions/, libraries/, assets/), como o Starling faz no celular (starling-account files.rs),
para o sunrise-prepare preparar os recursos do teste. Os sons ficam de fora (o teste roda mudo).

    python3 testes/hog/baixar_minecraft.py PASTA
"""
import concurrent.futures
import hashlib
import json
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
META = "https://piston-meta.mojang.com"
RECURSOS = "https://resources.download.minecraft.net"


def baixar(url, destino: Path, sha1=None, tentativas=4):
    if destino.is_file() and (sha1 is None or hashlib.sha1(destino.read_bytes()).hexdigest() == sha1):
        return destino.read_bytes()
    erro = None
    for _ in range(tentativas):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "starling-teste"}),
                                        timeout=120) as r:
                dados = r.read()
            if sha1 and hashlib.sha1(dados).hexdigest() != sha1:
                raise ValueError(f"sha1 errado: {url}")
            destino.parent.mkdir(parents=True, exist_ok=True)
            destino.write_bytes(dados)
            return dados
        except Exception as e:  # noqa: BLE001
            erro = e
    raise SystemExit(f"falhou: {url}: {erro}")


def vale(lib):
    regras = lib.get("rules")
    if not regras:
        return True
    ok = False
    for r in regras:
        os_ = r.get("os", {}).get("name")
        if os_ is None or os_ == "linux":
            ok = r.get("action") == "allow"
    return ok


def main():
    pasta = Path(sys.argv[1]).resolve()
    lock = json.loads((ROOT / "research-lock.json").read_text())["minecraft"]
    v = lock["version"]
    vdir = pasta / "versions" / v
    manifesto = baixar(f"{META}/v1/packages/{lock['manifest_sha1']}/{v}.json", vdir / f"{v}.json",
                       lock["manifest_sha1"])
    j = json.loads(manifesto)
    tarefas = [
        (j["downloads"]["client"]["url"], vdir / f"{v}.jar", lock["client_sha1"]),
        (j["downloads"]["server"]["url"], vdir / f"{v}-server.jar", lock["server_sha1"]),
    ]
    for lib in j["libraries"]:
        art = lib.get("downloads", {}).get("artifact")
        if art and vale(lib) and ".." not in art["path"]:
            tarefas.append((art["url"], pasta / "libraries" / art["path"], art["sha1"]))
    idx = j["assetIndex"]
    indice = json.loads(baixar(idx["url"], pasta / "assets/indexes" / f"{idx['id']}.json", idx["sha1"]))
    for nome, o in indice["objects"].items():
        if nome.startswith("minecraft/sounds/") or nome.endswith(".ogg"):
            continue
        h = o["hash"]
        tarefas.append((f"{RECURSOS}/{h[:2]}/{h}", pasta / "assets/objects" / h[:2] / h, h))
    with concurrent.futures.ThreadPoolExecutor(16) as ex:
        list(ex.map(lambda t: baixar(*t), tarefas))
    print(f"Minecraft {v}: {len(tarefas)} arquivos em {pasta}")


if __name__ == "__main__":
    main()
