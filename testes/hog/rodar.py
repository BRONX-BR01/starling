#!/usr/bin/env python3
"""O teste automático do Mão de Deus: abre um mundo criativo no jogo de PC com o mod embutido
(testes/hog/montar.py), escolhe cada poder com `/hogpoder_<poder>`, põe um zumbi parado na frente,
aperta U como o jogador faria e tira prints em vários momentos. Os prints e o log do jogo vão para
SAIDA (o workflow os sobe como artefato).

    python3 testes/hog/rodar.py --jogo jogo/sunrise-client --ctl target/fast/sunrise-ctl \
        --recursos .local/sunrise-client/26.3 --saida saida [--poder void]
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ZUMBI = 'summon minecraft:zombie ~ ~ ~6 {NoAI:1b,PersistenceRequired:1b,Silent:1b}'
OLHAR_ZUMBI = ('look', 0, 12)

# Cada poder: a lista de passos. ('k', tecla, ação), ('w', ticks), ('s', nome), ('look', yaw, pitch),
# ('c', comando), ('zumbi',).
TECLA = {'celeste': 'u', 'materia': 'v', 'telecinese': 'z', 'visao_termica': 'b', 'supervelocidade': 'x',
         'void': 'n', 'temporal': 'h', 'realidade': 'y', 'eletrocinese': 'j', 'diagnostico': 'z'}

ROTEIRO = {
    # O brilho somado (energySwirl) do motor: o creeper carregado vanilla e a mão da Telecinese.
    'diagnostico': [('c', 'summon minecraft:creeper ~ ~ ~4 {NoAI:1b,powered:1b,Silent:1b}'), ('look', 0, 10),
                    ('w', 20), ('s', 'creeper_carregado'), ('c', 'kill @e[type=creeper]'),
                    ('c', 'hogpoder_telecinese'), ('zumbi',), ('look', 0, 12), ('w', 10), ('k', 'u', 'down'),
                    ('w', 30), ('s', 'tk_mao'), ('k', 'f5', 'tap'), ('k', 'f5', 'tap'), ('look', 180, 8), ('w', 10),
                    ('s', 'tk_terceira_frente'), ('k', 'f5', 'tap'), ('k', 'u', 'up')],
    # Meio-dia: o sol fica bem no alto, onde a Celeste o pega.
    'celeste': [('zumbi',), ('look', 0, -89), ('k', 'u', 'down'), ('w', 30), ('s', 'puxando'), ('w', 60),
                ('s', 'segurando'), OLHAR_ZUMBI, ('w', 20), ('s', 'mirando'), ('k', 'u', 'up'), ('w', 20),
                ('s', 'lancado'), ('w', 60), ('s', 'impacto'),
                # o sol renasce da cratera e sobe (2,5 s + 5 s): até lá os outros poderes esperam, como no jar
                ('w', 200)],
    'materia': [('zumbi',), OLHAR_ZUMBI, ('w', 10), ('k', 'u', 'tap'), ('w', 6), ('s', 'estalo'), ('w', 15),
                ('s', 'po'), ('w', 40), ('s', 'fim')],
    'telecinese': [('zumbi',), OLHAR_ZUMBI, ('w', 10), ('k', 'u', 'down'), ('w', 20), ('s', 'pegou'),
                   ('look', 0, -20), ('w', 30), ('s', 'levantou'), ('k', 'u', 'up'), ('w', 20), ('s', 'soltou')],
    'visao_termica': [('zumbi',), OLHAR_ZUMBI, ('w', 10), ('k', 'u', 'down'), ('w', 30), ('s', 'olhos'),
                      ('w', 40), ('s', 'laser'), ('k', 'u', 'up'), ('w', 30), ('s', 'fim')],
    'supervelocidade': [('zumbi',), OLHAR_ZUMBI, ('k', 'u', 'tap'), ('w', 30), ('s', 'lenta'),
                        ('c', 'summon minecraft:arrow ~ ~3 ~3 {Motion:[0.0,0.2,0.6]}'), ('w', 20), ('s', 'flecha'),
                        # os fantasmas de quem corre na bolha (em terceira pessoa, de costas)
                        ('k', 'f5', 'tap'), ('look', 0, 20), ('k', 'w', 'down'), ('w', 12), ('s', 'fantasmas'),
                        ('k', 'w', 'up'), ('k', 'f5', 'tap'), ('k', 'f5', 'tap'),
                        ('k', 'u', 'tap'), ('w', 30), ('s', 'fim')],
    'void': [('zumbi',), OLHAR_ZUMBI, ('w', 10), ('k', 'u', 'tap'), ('w', 3), ('s', 'clarao'), ('w', 10),
             ('s', 'fumaca'), ('w', 50), ('s', 'sombra'), ('look', 0, 15), ('w', 5), ('s', 'sombra_chao')],
    'temporal': [('k', 'u', 'down'), ('w', 40), ('s', 'acelerando'), ('w', 60), ('s', 'rapido'),
                 ('k', 'u', 'up'), ('w', 40), ('s', 'parou'), ('k', 'g', 'tap'), ('w', 20), ('s', 'marcador'),
                 ('c', 'setblock ~2 ~ ~2 minecraft:gold_block'), ('w', 40), ('k', 'g', 'tap'), ('w', 10),
                 ('s', 'voltando'), ('w', 60), ('s', 'voltou')],
    'realidade': [('look', 0, 70), ('k', 'u', 'down'), ('w', 30), ('s', 'carga'), ('k', 'u', 'up'),
                  ('look', 0, 10), ('w', 15), ('s', 'onda'), ('w', 40), ('s', 'reescrita'), ('w', 60),
                  ('s', 'ativa')],
    # Como as cenas `el_invocar`/`el_carregado` do autoteste do jar (referencia-hog): carga olhando o céu,
    # a câmera de frente e de costas com zumbis perto, a primeira pessoa e um raio.
    'eletrocinese': [('c', 'summon minecraft:zombie ~3 ~ ~3 {NoAI:1b,PersistenceRequired:1b,Silent:1b}'),
                     ('c', 'summon minecraft:zombie ~-4 ~ ~2 {NoAI:1b,PersistenceRequired:1b,Silent:1b}'),
                     ('c', 'summon minecraft:zombie ~1 ~ ~5 {NoAI:1b,PersistenceRequired:1b,Silent:1b}'),
                     ('c', 'effect give @e[type=zombie] minecraft:fire_resistance infinite 0 true'),
                     ('look', 0, -70), ('k', 'u', 'down'), ('w', 12), ('s', '1_carga'), ('w', 8), ('s', '1_rajada'),
                     ('w', 20), ('s', '1_2_carga'), ('k', 'u', 'up'), ('w', 8), ('s', '1_3_mao_ceu'),
                     ('k', 'f5', 'tap'), ('k', 'f5', 'tap'), ('look', 180, 8), ('w', 20), ('s', '2_arcos_frente_a'),
                     ('w', 4), ('s', '2_arcos_frente_b'), ('k', 'f5', 'tap'), ('k', 'f5', 'tap'),
                     ('look', 0, 20), ('w', 10), ('s', '3_arcos_costas_a'), ('w', 4), ('s', '3_arcos_costas_b'),
                     ('k', 'f5', 'tap'), ('k', 'f5', 'tap'), ('look', 0, 25), ('w', 5), ('s', '4_primeira_pessoa_a'),
                     ('w', 3), ('s', '4_primeira_pessoa_b'), ('w', 3), ('s', '4_primeira_pessoa_c'),
                     ('look', 30, 20), ('k', 'u', 'tap'), ('w', 2), ('s', '5_raio_a'), ('w', 3), ('s', '5_raio_b'),
                     ('w', 25), ('s', '6_depois'), ('look', 0, 60), ('w', 5), ('s', '7_marca'),
                     # Com a tempestade ainda ativa, os outros poderes têm de continuar funcionando.
                     ('c', 'hogpoder_materia'), ('zumbi',), ('look', 0, 12), ('w', 10), ('k', 'u', 'tap'), ('w', 20),
                     ('s', '8_materia_depois'), ('c', 'hogpoder_telecinese'), ('zumbi',), ('look', 0, 12), ('w', 10),
                     ('k', 'u', 'down'), ('w', 20), ('s', '8_telecinese_depois'), ('k', 'u', 'up'), ('w', 30),
                     ('c', 'hogpoder_supervelocidade'), ('k', 'u', 'tap'), ('w', 20), ('s', '8_lenta_depois'),
                     ('k', 'u', 'tap'), ('w', 20), ('c', 'hogpoder_visao_termica'), ('zumbi',), ('look', 0, 12),
                     ('k', 'u', 'down'), ('w', 40), ('s', '8_laser_depois'), ('k', 'u', 'up'), ('w', 20)],
}


class Jogo:
    def __init__(self, ctl, socket, pasta, env, saida):
        self.base = [str(ctl), '--socket', str(socket)]
        self.pasta, self.env, self.saida = pasta, env, saida
        self.registro = []

    def __call__(self, *palavras, timeout=120, pode_falhar=False):
        r = subprocess.run(self.base + [str(p) for p in palavras], cwd=self.pasta, env=self.env,
                           capture_output=True, text=True, timeout=timeout)
        linha = f'$ {" ".join(map(str, palavras))} -> {r.returncode} {r.stdout.strip()[-300:]} {r.stderr.strip()[-300:]}'
        print(linha, flush=True)
        self.registro.append(linha)
        if 'did not answer' in r.stdout + r.stderr:
            self.pilhas()
        if r.returncode and not pode_falhar:
            raise RuntimeError(linha)
        return r


    def pilhas(self):
        """O servidor integrado parou de responder: as pilhas de todas as threads do jogo (uma vez)."""
        if getattr(self, '_pilhas', False):
            return
        self._pilhas = True
        pid = subprocess.run(['pgrep', '-x', 'sunrise-client'], capture_output=True, text=True).stdout.split()
        if not pid:
            print('pilhas: processo do jogo não encontrado', flush=True)
            return
        r = subprocess.run(['sudo', 'gdb', '-p', pid[0], '-batch', '-ex', 'set pagination off',
                            '-ex', 'thread apply all bt 60'], capture_output=True, text=True, timeout=300)
        (self.saida / 'pilhas.txt').write_text(r.stdout + r.stderr)
        print('=== PILHAS (gdb)', flush=True)
        print(r.stdout[-60000:], flush=True)


def medir(saida: Path):
    """Uma medida de cada print no log (não se baixa o artefato daqui): a fração de pixels de brilho
    elétrico (branco-azulado) no quadrante da mão e na tela, e o brilho médio."""
    try:
        from PIL import Image
    except ImportError:
        print('medir: sem Pillow', flush=True)
        return
    for f in sorted(saida.glob('*.png')):
        im = Image.open(f).convert('RGB').resize((160, 90))
        px = list(im.getdata())
        def eletrico(p):
            r, g, b = p
            return b > 200 and g > 170 and b >= r and (r + g + b) > 600
        tela = sum(map(eletrico, px)) / len(px)
        cheia = Image.open(f).convert('RGB')
        w, h = cheia.size
        mao = list(cheia.crop((int(w * 0.6), int(h * 0.45), w, int(h * 0.92))).getdata())
        na_mao = sum(1 for p in mao if min(p) > 200 and p[2] >= p[0]) / len(mao)
        media = sum(sum(p) for p in px) / (3 * len(px))
        print(f'MEDIDA {f.name}: elétrico tela {tela:.4f} branco na mão {na_mao:.5f} brilho {media:.0f}', flush=True)
        # O print, pequeno, no próprio log (o artefato não é alcançável de onde se analisa).
        import base64
        import io
        b = io.BytesIO()
        cheia.resize((640, 360)).save(b, 'JPEG', quality=72)
        print(f'IMAGEM {f.name} {base64.b64encode(b.getvalue()).decode()}', flush=True)


def ambiente(pasta: Path):
    env = dict(os.environ)
    for k, nome in (('SUNRISE_HOME', 'home'), ('SUNRISE_LAUNCHER_HOME', 'launcher'), ('XDG_DATA_HOME', 'xdg-data'),
                    ('XDG_CONFIG_HOME', 'xdg-config')):
        (pasta / nome).mkdir(parents=True, exist_ok=True)
        env[k] = str(pasta / nome)
    env['SUNRISE_NO_AUDIO'] = '1'
    env['SUNRISE_LAUNCHER_NO_SELF_UPDATE'] = '1'
    env['SUNRISE_TELEMETRY_URL'] = 'off'
    return env


PODERES_MOD = set(ROTEIRO) - {'diagnostico'}


def main():
    a = argparse.ArgumentParser()
    a.add_argument('--jogo', type=Path, required=True)
    a.add_argument('--ctl', type=Path, required=True)
    a.add_argument('--recursos', type=Path, required=True)
    a.add_argument('--saida', type=Path, required=True)
    a.add_argument('--poder', action='append')
    args = a.parse_args()
    saida = args.saida.resolve()
    saida.mkdir(parents=True, exist_ok=True)
    raiz = Path(tempfile.mkdtemp(prefix='hog-teste-'))
    pasta = raiz / 'jogo'
    pasta.mkdir()
    (pasta / 'options.txt').write_text('onboardAccessibility:false\ntutorialStep:none\nchatVisibility:2\n')
    env = ambiente(raiz)
    socket = raiz / 'ctl.sock'
    j = Jogo(args.ctl.resolve(), socket, pasta, env, saida)
    falhas = []
    try:
        j('launch', '--world', 'Teste', '--creative', '--seed', '1', '--offscreen', '--wait',
          '--game', args.jogo.resolve(), '--resources', args.recursos.resolve(), '--game-dir', pasta, timeout=600)
        j('wait-ready', 180, timeout=240)
        for c in ('gamerule advance_time false', 'time set 1500', 'weather clear', 'gamerule spawn_mobs false',
                  'tp @s ~ ~ ~ 0 0', 'effect give @s minecraft:resistance infinite 255 true'):
            j('command', c, pode_falhar=True)
        j('wait', 40)
        j('screenshot', saida / '00_mundo.png', pode_falhar=True)
        poderes = args.poder or list(ROTEIRO)
        for poder in poderes:
            print(f'=== {poder}', flush=True)
            try:
                # Cada poder numa plataforma nova no alto (acima dos morros), longe das crateras do anterior.
                x = 3000 + 400 * poderes.index(poder)
                j('command', f'tp @s {x} 231 0 0 0', pode_falhar=True)
                j('wait', 80)
                j('command', f'fill {x - 15} 230 -15 {x + 15} 230 15 minecraft:grass_block', pode_falhar=True)
                j('command', f'fill {x - 15} 231 -15 {x + 15} 250 15 minecraft:air', pode_falhar=True)
                # Planície, como o mundo do teste do jar: chove (a Tempestade) e a grama é verde.
                # (`fillbiome` aceita até 32768 blocos por vez: em cubos de 32.)
                for bx in (-48, -16, 16):
                    for bz in (-48, -16, 16):
                        j('command', f'fillbiome {x + bx} 224 {bz} {x + bx + 31} 255 {bz + 31} minecraft:plains', pode_falhar=True)
                j('wait', 20)
                j('command', f'tp @s {x} 231 0 0 0', pode_falhar=True)
                j('command', 'kill @e[type=!player]', pode_falhar=True)
                j('command', 'time set 6000', pode_falhar=True)
                j('command', 'weather clear', pode_falhar=True)
                if poder in PODERES_MOD:
                    j('command', f'hogpoder_{poder}')
                j('look', 0, 0)
                j('wait', 20)
                atual = poder
                for passo in ROTEIRO[poder]:
                    tipo = passo[0]
                    if tipo == 'zumbi':
                        j('command', ZUMBI, pode_falhar=True)
                        # De dia o zumbi pegaria fogo e o fogo cobriria os efeitos.
                        j('command', 'effect give @e[type=zombie] minecraft:fire_resistance infinite 0 true',
                          pode_falhar=True)
                        j('command', 'item replace entity @e[type=zombie] armor.head with minecraft:leather_helmet',
                          pode_falhar=True)
                        j('wait', 10)
                    elif tipo == 'look':
                        j('look', passo[1], passo[2])
                    elif tipo == 'k':
                        # 'u' no roteiro é a tecla do poder do momento (cada poder na sua, como no jar).
                        j('key', TECLA[atual] if passo[1] == 'u' else passo[1], passo[2])
                    elif tipo == 'w':
                        j('wait', passo[1])
                    elif tipo == 's':
                        j('screenshot', saida / f'{poder}_{passo[1]}.png', pode_falhar=True)
                        r = j('state', pode_falhar=True)
                        (saida / f'{poder}_{passo[1]}.state.json').write_text(r.stdout)
                    elif tipo == 'c':
                        j('command', passo[1], pode_falhar=True)
                        if passo[1].startswith('hogpoder_'):
                            atual = passo[1].removeprefix('hogpoder_')
                j('key', TECLA[atual], 'up', pode_falhar=True)
                j('wait', 60)
            except Exception as e:  # noqa: BLE001
                falhas.append(f'{poder}: {e}')
                print(f'FALHA {poder}: {e}', flush=True)
                if j('state', pode_falhar=True).returncode:
                    break
        j('quit', pode_falhar=True, timeout=120)
        medir(saida)
    except Exception as e:  # noqa: BLE001
        falhas.append(f'geral: {e}')
        print(f'FALHA: {e}', flush=True)
    finally:
        (saida / 'comandos.txt').write_text('\n'.join(j.registro) + '\n')
        for log in list(raiz.rglob('*.log')) + list(raiz.rglob('crash-reports/*')):
            try:
                shutil.copy2(log, saida / f'log_{log.parent.name}_{log.name}')
            except OSError:
                pass
        (saida / 'falhas.json').write_text(json.dumps(falhas, ensure_ascii=False, indent=1))
    print(json.dumps(falhas, ensure_ascii=False))
    return 1 if falhas else 0


if __name__ == '__main__':
    sys.exit(main())
