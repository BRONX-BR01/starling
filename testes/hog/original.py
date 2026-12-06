#!/usr/bin/env python3
"""O Mão de Deus original (Forge 1.20.1) com o autoteste dele, numa tela virtual: as fotos de referência.

O jar tem um autoteste próprio (`handofgod.client.AutoTeste`), ligado por propriedades do Java
(`-Dhand_of_god.autoteste=true -Dhand_of_god.eletro=invocar`...): ele monta a cena, aperta as teclas e
salva prints em `screenshots/<cena>/`. Este script instala o Forge (portablemc), gera um mundo com o
servidor vanilla, liga o cliente nesse mundo e espera o `AUTOTESTE FIM`.

  python3 original.py --jar hog.jar --pasta /tmp/mc --saida saida -D hand_of_god.eletro=invocar
"""
import argparse
import json
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

MC = '1.20.1'


def baixar(url, destino):
    destino.parent.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(url) as r, open(destino, 'wb') as f:
        shutil.copyfileobj(r, f)


def servidor_vanilla(pasta):
    manifesto = json.load(urllib.request.urlopen('https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'))
    url = next(v['url'] for v in manifesto['versions'] if v['id'] == MC)
    jar = pasta / 'server.jar'
    if not jar.exists():
        baixar(json.load(urllib.request.urlopen(url))['downloads']['server']['url'], jar)
    return jar


def gerar_mundo(pasta, java, saves):
    """O servidor vanilla gera `Teste` (semente 1) e para; o level.dat vira criativo com comandos."""
    srv = pasta / 'servidor'
    srv.mkdir(parents=True, exist_ok=True)
    jar = servidor_vanilla(srv)
    (srv / 'eula.txt').write_text('eula=true\n')
    (srv / 'server.properties').write_text('level-name=Teste\nlevel-seed=1\ngamemode=creative\nonline-mode=false\n'
                                           'spawn-protection=0\nmax-tick-time=-1\n')
    p = subprocess.Popen([java, '-Xmx2G', '-jar', str(jar), '--nogui'], cwd=srv, stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    for linha in p.stdout:
        print('[servidor]', linha.rstrip(), flush=True)
        if 'Done (' in linha:
            p.stdin.write('stop\n')
            p.stdin.flush()
    p.wait()
    import nbtlib
    dat = nbtlib.load(srv / 'Teste' / 'level.dat')
    dat['Data']['allowCommands'] = nbtlib.Byte(1)
    dat['Data']['GameType'] = nbtlib.Int(1)
    dat.save()
    if (saves / 'Teste').exists():
        shutil.rmtree(saves / 'Teste')
    shutil.copytree(srv / 'Teste', saves / 'Teste')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--jar', required=True)
    ap.add_argument('--pasta', required=True)
    ap.add_argument('--saida', required=True)
    ap.add_argument('-D', action='append', default=[], help='propriedade do Java para o autoteste')
    ap.add_argument('--tempo', type=int, default=900, help='segundos até desistir')
    a = ap.parse_args()
    pasta = Path(a.pasta).resolve()
    saida = Path(a.saida).resolve()
    saida.mkdir(parents=True, exist_ok=True)
    trabalho = pasta / 'jogo'
    (trabalho / 'mods').mkdir(parents=True, exist_ok=True)
    shutil.copy2(a.jar, trabalho / 'mods' / 'hand_of_god-0.1.0.jar')
    (trabalho / 'options.txt').write_text('onboardAccessibility:false\ntutorialStep:none\npauseOnLostFocus:false\n'
                                          'renderDistance:8\nsimulationDistance:8\nsoundCategory_master:0.0\n')

    base = ['portablemc', '--main-dir', str(pasta / 'mc'), 'start', '--mc-dir', str(trabalho)]
    subprocess.run(base + ['--dry', f'forge:{MC}'], check=True)
    gerar_mundo(pasta, shutil.which('java'), trabalho / 'saves')

    props = ','.join(['-Dhand_of_god.autoteste=true', '-Xmx3G'] + [f'-D{d}' for d in a.D])
    cmd = base + ['-u', 'Teste', '--join-world', 'Teste', '--resolution', '1280x720', f'--jvm-arg={props}', f'forge:{MC}']
    print('comando:', ' '.join(cmd), flush=True)
    saida_jogo = open(saida / 'cliente.log', 'w')
    p = subprocess.Popen(cmd, stdout=saida_jogo, stderr=subprocess.STDOUT)
    latest = trabalho / 'logs' / 'latest.log'
    inicio = time.time()
    lidas = 0
    fim = False
    while p.poll() is None and time.time() - inicio < a.tempo:
        time.sleep(2)
        if not latest.exists():
            continue
        linhas = latest.read_text(errors='replace').splitlines()
        for linha in linhas[lidas:]:
            if 'Hand of God' in linha or 'Exception' in linha or '/ERROR' in linha:
                print(linha, flush=True)
            if 'AUTOTESTE FIM' in linha:
                fim = True
        lidas = len(linhas)
        if fim:
            time.sleep(3)
            break
    if p.poll() is None:
        p.terminate()
        try:
            p.wait(30)
        except subprocess.TimeoutExpired:
            p.kill()
    saida_jogo.close()
    fotos = trabalho / 'screenshots'
    if fotos.exists():
        shutil.copytree(fotos, saida / 'screenshots', dirs_exist_ok=True)
    for f in (trabalho / 'logs').glob('*.log'):
        shutil.copy2(f, saida / f.name)
    print('fim do autoteste:', fim, flush=True)
    # As fotos, pequenas, no próprio log (o artefato não é alcançável de onde se compara).
    try:
        import base64
        import io
        from PIL import Image
        for f in sorted((saida / 'screenshots').rglob('*.png')):
            b = io.BytesIO()
            Image.open(f).convert('RGB').resize((640, 360)).save(b, 'JPEG', quality=72)
            print(f'IMAGEM {f.parent.name}__{f.name} {base64.b64encode(b.getvalue()).decode()}', flush=True)
    except Exception as e:  # noqa: BLE001
        print('sem imagens no log:', e, flush=True)
    return 0


if __name__ == '__main__':
    sys.exit(main())
