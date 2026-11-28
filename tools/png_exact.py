"""PNG read and written exactly, with the standard library only: the pictures the game writes, for the tools that
compare them pixel for pixel (tools/test_frame_identity_parity.py, tools/shader_scenes_report.py).

`decode` takes a whole, non-interlaced PNG of 8 or 16 bits per channel (grey, grey and alpha, RGB or RGBA: the
game's 8-bit screenshots and its 16-bit HDR ones) and refuses every way a file can be damaged, naming it: a chunk
running past the file, a bad CRC, an IHDR that is not the first chunk, short, repeated or of a method PNG doesn't
define, a missing IEND or bytes after it, and a compressed stream that is invalid, cut short, followed by more
bytes, or longer or shorter than the rows. `unfilter` gives the pixel rows; `write_png` writes 8-bit pictures."""
import struct
import zlib
from pathlib import Path

SIGNATURE = b"\x89PNG\r\n\x1a\n"
# PNG's colour types and the channels each holds (PNG 1.2, 4.1.1): grey, RGB, grey and alpha, RGBA.
CHANNELS = {0: 1, 2: 3, 4: 2, 6: 4}


class PngError(ValueError):
    """A picture these tools can't compare; the message says why."""


def decode(path, size=None):
    """(width, height, bytes per pixel, the decompressed filtered rows, (bit depth, colour type)) of a checked PNG.
    With `size` ([width, height]), a picture of another size is refused before its pixels are decompressed, which
    bounds the memory a picture takes."""
    data = Path(path).read_bytes()
    if data[:8] != SIGNATURE:
        raise PngError(f"{path}: not a PNG")
    pos, header, chunks, ended = 8, None, [], False
    while pos < len(data):
        if pos + 12 > len(data):
            raise PngError(f"{path}: a chunk header runs past the end of the file")
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        end = pos + 8 + length
        if end + 4 > len(data):
            raise PngError(f"{path}: chunk {kind!r} runs past the end of the file")
        body = data[pos + 8:end]
        if struct.unpack(">I", data[end:end + 4])[0] != zlib.crc32(kind + body):
            raise PngError(f"{path}: chunk {kind!r} fails its CRC")
        if pos == 8 and kind != b"IHDR":
            raise PngError(f"{path}: the first chunk is {kind!r}, not IHDR")
        pos = end + 4
        if kind == b"IHDR":
            if header is not None:
                raise PngError(f"{path}: a second IHDR")
            if len(body) != 13:
                raise PngError(f"{path}: IHDR is {len(body)} bytes, not 13")
            header = struct.unpack(">IIBBBBB", body)
            if header[4] != 0 or header[5] != 0:
                raise PngError(f"{path}: IHDR compression method {header[4]} or filter method {header[5]} is not 0, "
                               "the only one PNG defines")
        elif kind == b"IDAT":
            chunks.append(body)
        elif kind == b"IEND":
            if body:
                raise PngError(f"{path}: IEND carries {len(body)} bytes; it must be empty")
            ended = True
            break
    if header is None:
        raise PngError(f"{path}: no IHDR")
    if not ended:
        raise PngError(f"{path}: no IEND: the file is cut short")
    if pos != len(data):
        raise PngError(f"{path}: {len(data) - pos} bytes after IEND")
    width, height, depth, colour, _, _, interlace = header
    if size is not None and [width, height] != list(size):
        raise PngError(f"{path}: {width}x{height}, the scene asks for {size[0]}x{size[1]}")
    if depth not in (8, 16) or colour not in CHANNELS or interlace:
        raise PngError(f"{path}: bit depth {depth}, colour type {colour}, interlace {interlace}: not a picture the "
                       "game writes")
    bpp = CHANNELS[colour] * depth // 8
    expected = (width * bpp + 1) * height
    stream = zlib.decompressobj()
    try:
        raw = stream.decompress(b"".join(chunks), expected + 1)
    except zlib.error as error:
        raise PngError(f"{path}: invalid image data ({error})") from None
    if not stream.eof:
        raise PngError(f"{path}: the image data is cut short or longer than its rows")
    if stream.unused_data or stream.unconsumed_tail:
        raise PngError(f"{path}: bytes after the image data's compressed stream")
    if len(raw) != expected:
        raise PngError(f"{path}: {len(raw)} bytes of rows, {expected} expected")
    stride = width * bpp + 1
    for y in range(height):
        if raw[y * stride] > 4:
            raise PngError(f"{path}: unknown filter type {raw[y * stride]}")
    return width, height, bpp, raw, (depth, colour)


def unfilter(width, height, bpp, raw):
    """The pixel rows (bytearrays) of a decompressed, filtered PNG stream (PNG 1.2, 6: None, Sub, Up, Average,
    Paeth, on bytes)."""
    stride = width * bpp
    rows, previous = [], bytearray(stride)
    for y in range(height):
        kind = raw[y * (stride + 1)]
        row = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        if kind == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 255
        elif kind == 2:
            for i in range(stride):
                row[i] = (row[i] + previous[i]) & 255
        elif kind == 3:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + previous[i]) >> 1)) & 255
        elif kind == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = previous[i]
                c = previous[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                row[i] = (row[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(row)
        previous = row
    return rows


def write_png(path, width, height, rows, colour=2):
    """An 8-bit PNG of `rows` (bytes each, unfiltered): RGB, width * 3 each, or with colour type 6 RGBA, width * 4."""
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    stream = b"".join(b"\0" + bytes(r) for r in rows)
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(path).write_bytes(SIGNATURE + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, colour, 0, 0, 0))
                           + chunk(b"IDAT", zlib.compress(stream, 6)) + chunk(b"IEND", b""))
