#!/usr/bin/env python3
"""A comparator's output and a hopper's cooldown loaded from disk in another type, then reloaded, against vanilla 26.3.

Vanilla reads a hopper's `TransferCooldown` and a comparator's `OutputSignal` with `getIntOr` (any number type, a
default for anything else) and saves them with `putInt` (`HopperBlockEntity`, `ComparatorBlockEntity`). A world
holds them in another type when a tool, an old save or an edited file wrote it so. Vanilla 26.3 makes one flat world
and saves hoppers and comparators far from spawn, then this script rewrites their values in the region file in every
number type and as a string. Vanilla's dedicated server and Sunrise's (`sunrise-client --dedicated --nogui`) each
load a copy, with no player on it and ticks frozen: the console forceloads the chunk (its first load, from disk),
reads each value back (`data get block <pos> <key>`), removes the ticket, waits until the chunk is unloaded (saved
and dropped), forceloads it again and reads them once more. Every reply must match vanilla's exactly, number type
included.

    python3 tools/test_redstone_reload_parity.py [--binary PATH]
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import struct
import sys
import time
import zlib

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from tools import lab, test_locator_bar_parity as net, test_rust_parity as base
from tools.test_dedicated_server_parity import Server

NAME = 'redstone-reload-parity'
X, Y, Z = 1000, -60, 1000
# The value each block entity is given, by SNBT; one hopper and one comparator per value.
VALUES = ['7', '23s', '-1b', '4294967297L', '-1.5f', '15.75d', '"wrong"']
BLOCKS = [('minecraft:hopper', 'TransferCooldown', 0), ('minecraft:comparator', 'OutputSignal', 2)]


def say(line):
    """A console reply without the log prefix (vanilla's `[time] [thread/LEVEL]: `, Sunrise's own)."""
    return re.sub(r'^.*?\]: ', '', line).strip()


class Console:
    def __init__(self, server):
        self.server, self.n = server, 0

    def __call__(self, *commands, timeout=60):
        self.n += 1
        mark = f'RELOADMARK{self.n}X'
        start = len(self.server.lines)
        for command in commands:
            self.server.console(command)
        self.server.console('say ' + mark)
        end = time.time() + timeout
        while time.time() < end:
            lines = self.server.lines[start:]
            for i, line in enumerate(lines):
                if mark in line:
                    return [say(l) for l in lines[:i]]
            if self.server.process.poll() is not None:
                raise AssertionError(f'{self.server.log_path.name}: the server exited')
            time.sleep(0.02)
        raise AssertionError(f'{self.server.log_path.name}: no reply to {commands[:1]} in {timeout} s')

    def until(self, command, reply, timeout=120):
        end = time.time() + timeout
        while time.time() < end:
            if any(reply in l for l in self(command)):
                return
            time.sleep(0.25)
        raise AssertionError(f'{self.server.log_path.name}: {command!r} never answered {reply!r}')


def overworld(command):
    # Sunrise keeps the level an `execute in` named for the next plain command: name the level every time.
    return 'execute in minecraft:overworld run ' + command


def positions():
    for b, (block, key, dz) in enumerate(BLOCKS):
        for i, value in enumerate(VALUES):
            yield block, key, value, (X + i, Y, Z + dz)


def read(console):
    return [line for block, key, value, (x, y, z) in positions()
            for line in console(overworld(f'data get block {x} {y} {z} {key}'))]


# NBT, kept exact: (tag id, value) for every tag, so a rewrite changes only what it is told to.
def read_tag(data, at, tag):
    def take(fmt):
        nonlocal at
        size = struct.calcsize(fmt)
        value = struct.unpack_from(fmt, data, at)
        at += size
        return value
    if tag in (1, 2, 3, 4, 5, 6):
        return (tag, take('>' + 'bhiqfd'[tag - 1])[0]), at
    if tag in (7, 11, 12):
        (n,) = take('>i')
        return (tag, list(take(f'>{n}' + {7: 'b', 11: 'i', 12: 'q'}[tag]))), at
    if tag == 8:
        (n,) = take('>H')
        text = data[at:at + n]
        return (8, text), at + n
    if tag == 9:
        inner, n = take('>bi')
        items = []
        for _ in range(max(n, 0)):
            item, at = read_tag(data, at, inner)
            items.append(item)
        return (9, (inner, items)), at
    if tag == 10:
        out = []
        while True:
            (t,) = take('>b')
            if t == 0:
                return (10, out), at
            (n,) = take('>H')
            name = data[at:at + n]
            at += n
            value, at = read_tag(data, at, t)
            out.append((name, value))
    raise ValueError(f'bad NBT tag {tag}')


def write_tag(tag):
    kind, value = tag
    if kind in (1, 2, 3, 4, 5, 6):
        return struct.pack('>' + 'bhiqfd'[kind - 1], value)
    if kind in (7, 11, 12):
        return struct.pack('>i', len(value)) + struct.pack(f'>{len(value)}' + {7: 'b', 11: 'i', 12: 'q'}[kind], *value)
    if kind == 8:
        return struct.pack('>H', len(value)) + value
    if kind == 9:
        inner, items = value
        return struct.pack('>bi', inner, len(items)) + b''.join(write_tag(item) for item in items)
    return b''.join(struct.pack('>bH', v[0], len(n)) + n + write_tag(v) for n, v in value) + b'\0'


def snbt_tag(text):
    """The few SNBT values VALUES holds, as tags."""
    if text.startswith('"'):
        return (8, text.strip('"').encode())
    kind = {'b': 1, 's': 2, 'L': 4, 'f': 5, 'd': 6}.get(text[-1], 3)
    number = text[:-1] if kind != 3 else text
    return (kind, float(number) if kind in (5, 6) else int(number))


def rewrite_region(region, wanted):
    """Every chunk of `region` again, with the block entities at the positions of `wanted` given those values."""
    data = bytearray(region.read_bytes())
    chunks, done = {}, set()
    for i in range(1024):
        offset = int.from_bytes(data[i * 4:i * 4 + 3], 'big')
        if offset == 0:
            continue
        start = offset * 4096
        (length,) = struct.unpack_from('>i', data, start)
        if data[start + 4] != 2:
            raise AssertionError(f'{region}: chunk {i} is not zlib-compressed')
        raw = zlib.decompress(bytes(data[start + 5:start + 4 + length]))
        (root_kind,) = struct.unpack_from('>b', raw, 0)
        (name_size,) = struct.unpack_from('>H', raw, 1)
        root, _ = read_tag(raw, 3 + name_size, root_kind)
        for name, (kind, rows) in root[1]:
            if name != b'block_entities':
                continue
            for _, fields in rows[1]:
                ints = {n: v[1] for n, v in fields if v[0] == 3}
                pos = (ints.get(b'x'), ints.get(b'y'), ints.get(b'z'))
                if pos in wanted:
                    key, value = wanted[pos]
                    fields[:] = [(n, snbt_tag(value) if n == key.encode() else v) for n, v in fields]
                    done.add(pos)
        chunks[i] = raw[:3 + name_size] + write_tag(root)
    missing = set(wanted) - done
    if missing:
        raise AssertionError(f'{region}: no saved block entity at {sorted(missing)}')
    header, body = bytearray(8192), bytearray()
    header[4096:8192] = data[4096:8192]
    for i, raw in sorted(chunks.items()):
        packed = zlib.compress(raw)
        entry = struct.pack('>ib', len(packed) + 1, 2) + packed
        entry += b'\0' * (-len(entry) % 4096)
        sector = 2 + len(body) // 4096
        header[i * 4:i * 4 + 4] = (sector << 8 | len(entry) // 4096).to_bytes(4, 'big')
        body += entry
    region.write_bytes(bytes(header + body))


def saved_world(command, build, world):
    """The flat world with the block entities placed by vanilla, saved, then given the other types on disk."""
    directory = build / 'placed'
    net.server_dir(directory, world)
    server = Server(command, directory, 'placed')
    try:
        server.wait_for(r'Done \(')
        console = Console(server)
        console(overworld(f'forceload add {X} {Z}'))
        console.until(overworld(f'execute if loaded {X} {Y} {Z}'), 'Test passed')
        console(*(overworld(f'setblock {x} {y} {z} {block}{{{key}:0}}') for block, key, _, (x, y, z) in positions()))
        console(overworld(f'forceload remove {X} {Z}'))
        start = len(server.lines)
        server.console('save-all flush')
        server.wait_for('Saved the game', timeout=120, after=start)
    finally:
        server.stop()
    out = build / 'world'
    shutil.rmtree(out, ignore_errors=True)
    shutil.copytree(directory / 'world', out)
    # 26.3 keeps each level's regions under dimensions/<namespace>/<path>/ (the Overworld's too).
    region = out / 'dimensions' / 'minecraft' / 'overworld' / 'region' / f'r.{X >> 9}.{Z >> 9}.mca'
    rewrite_region(region, {(x, y, z): (key, value) for _, key, value, (x, y, z) in positions()})
    return out


def run_side(label, command, build, world):
    directory = build / label
    net.server_dir(directory, world)
    server = Server(command, directory, label)
    try:
        server.wait_for(r'Done \(')
        console = Console(server)
        console('tick freeze', 'gamerule random_tick_speed 0')
        console(overworld(f'forceload add {X} {Z}'))
        console.until(overworld(f'execute if loaded {X} {Y} {Z}'), 'Test passed')
        loaded = read(console)
        console(overworld(f'forceload remove {X} {Z}'))
        console.until(overworld(f'execute unless loaded {X} {Y} {Z}'), 'Test passed')
        console(overworld(f'forceload add {X} {Z}'))
        console.until(overworld(f'execute if loaded {X} {Y} {Z}'), 'Test passed')
        reloaded = read(console)
    finally:
        server.stop()
    return ['loaded ' + l for l in loaded] + ['reloaded ' + l for l in reloaded]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--binary', type=Path, help='an existing sunrise-client')
    args = parser.parse_args()
    lock, jars, libraries = base.verify_artifacts()
    build = lab.LOCAL / NAME
    shutil.rmtree(build, ignore_errors=True)
    build.mkdir(parents=True)
    dependencies = os.pathsep.join(map(str, [jars['server'], *libraries]))
    vanilla = ['java', '-Xmx2g', '-Duser.timezone=UTC', '-cp', dependencies, 'net.minecraft.server.Main', 'nogui']
    if args.binary:
        binary = args.binary.resolve(strict=True)
    else:
        import subprocess
        subprocess.run(['cargo', 'build', '--locked', '--profile', 'fast', '-p', 'sunrise-game', '--bin',
                        'sunrise-client', *lab.VANILLA_GAME], cwd=lab.ROOT, check=True)
        binary = lab.binary(lab.cargo_target() / 'fast', 'sunrise-client').resolve(strict=True)
    sunrise = [binary, '--resources', lab.RESOURCES, '--dedicated', '--nogui']
    world = saved_world(vanilla, build, net.generate_world(vanilla, build))
    expected = run_side('vanilla', vanilla, build, world)
    actual = run_side('sunrise', sunrise, build, world)
    (build / 'vanilla.txt').write_text('\n'.join(expected) + '\n')
    (build / 'sunrise.txt').write_text('\n'.join(actual) + '\n')
    wanted = len(VALUES) * len(BLOCKS)
    if sum('has the following block data' in l for l in expected) != 2 * wanted:
        raise AssertionError(f'vanilla did not answer every read (see {build}/vanilla.txt)')
    if expected != actual:
        import difflib
        raise AssertionError('the replies differ:\n' + '\n'.join(
            difflib.unified_diff(expected, actual, 'vanilla', 'sunrise', n=0, lineterm='')))
    print(f'redstone reload: {wanted} block entities read the same before and after a real reload (logs in {build})')
    return 0


if __name__ == '__main__':
    sys.exit(main())
