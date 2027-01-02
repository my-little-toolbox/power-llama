#!/usr/bin/env python3
"""Draws the icon of plugins, the `.llama` files: a page with the head of Llamelody, the mascot.

Writes plugin.svg, plugin.png, plugin-16.png, plugin-24.png, plugin-48.png, plugin.ico and plugin.icns next to
itself. Needs Pillow. The head is that of the skin Llamelody (https://github.com/power-llama/skins).
"""
from pathlib import Path

from PIL import Image

COLORS = {
    # Her face, and her headphones.
    'K': '1d1020', 'C': 'f7dfcb', 'D': 'ddb59c', 'W': 'fffaf0', 'P': 'e07c84', 'N': '3a3966', 'S': 'c9ccd8',
    'T': '2cb5c0', 'R': '84142f', 'G': 'ff7f93', 'B': 'ffafa8', 'Y': 'ffc84a', 'E': '5cf0f4',
    # The page, in the wool of her poncho.
    'r': 'c4233f', 'l': 'f0707c', 'd': '8e1633', 'n': '1e1c3c', 'f': 'fff0dc',
}
HEAD = [
    '......KK...........KK......',
    '.....KCCK.........KCCK.....',
    '.....KCPCK.......KCPCK.....',
    '.....KCPPK.......KPPCK.....',
    '.....KCPPK.KKKKK.KPPCK.....',
    '......KCPKKWWWWWKKPCK......',
    '......KNNKWWWWWWWKNNK......',
    '.....KNNKWWWWWWWWWKNNK.....',
    '....KNNKWWWDWWWWDWWKNNK....',
    '....KNKWWWDWWWWDWWWWKNK....',
    '...KNKCWWWWWWWDWWWWWCKNK...',
    '..KKNKCCWWKWWWKWWKWCCKNKK..',
    '.KSSNKCCKKCKKKCKKCKCCKNSSK.',
    'KSSNNKCCCCCCCCCCCCCCCKNNSSK',
    'KSTNNKCCKKKCCCCCKKKCCKNNTSK',
    'KSENNKCKCCCKCCCKCCCKCKNNESK',
    'KSTNNKCCCCCWWWWWCCCCCKNNTSK',
    'KSENNKCBBCWWPPPWWCBBCKNNESK',
    'KSSNNKCBBCWWWPWWWCBBCKNNSSK',
    '.KSSNKCCCKKKKKKKKKCCCKNSSK.',
    '..KKNKCCCCKRRRRRKCCCCKNKK..',
    '....KKDCCCKRGGGRKCCCDKK....',
    '......KDCCCKGGGKCCCDK......',
    '.......KKDCCKKKCCDKK.......',
    '.......KCKKDDDDDKKCK.......',
    '......KTYTKKKKKKKTYTK......',
    '......KKKKTYTYTYTKKKK......',
]
# Drawn again for the smallest sizes, where the other one would be a stain.
SMALL_HEAD = [
    '..KKK.....KKK..',
    '..KCPK...KPCK..',
    '..KCPKKKKKPCK..',
    '..KNKWWWWWKNK..',
    '.KNKWWWWWWWKNK.',
    '.KNWWWWWWWWWNK.',
    'KSNCWWCWCWWCNSK',
    'KTNCCCCCCCCCNTK',
    'KTNCCKCCCKCCNTK',
    'KTNCKCKCKCKCNTK',
    'KSNBCCCPCCCBNSK',
    '.KKCCKKKKKCCKK.',
    '...KCKGGGKCK...',
    '...KDCKGKCDK...',
    '....KKDDDKK....',
    '......KKK......',
]
WEAVE = ['YYYYY', 'nnTnn', 'nTfTn', 'TfYfT', 'nTfTn', 'nnTnn', 'YYYYY']


def draw(size, page, fold, head, head_top, weave):
    """`page`: its left, top, right and bottom, included."""
    grid = [['.'] * size for _ in range(size)]
    left, top, right, bottom = page
    for y in range(top, bottom + 1):
        for x in range(left, right + 1):
            # The corner that is folded, at the top right.
            across, down = x - (right - fold), y - top
            if across > down:
                continue
            border = x in (left, right) or y in (top, bottom) or (across == down and down <= fold)
            on_fold = across >= 0 and down <= fold
            edge = x == left + 1 or y == top + 1
            grid[y][x] = 'K' if border else 'f' if on_fold else 'l' if edge else 'r'
            if on_fold and not border and (across == 0 or down == fold):
                grid[y][x] = 'K'
    middle = (left + right + 1) // 2
    for dy, line in enumerate(weave):
        for x in range(left + 1, right):
            grid[bottom - len(weave) - 1 + dy][x] = line[(x - middle) % 5]
    for x in range(left + 1, right):
        grid[bottom - 1][x] = 'd'
    start = (size - len(head[0]) + 1) // 2
    for dy, line in enumerate(head):
        for dx, char in enumerate(line):
            if char != '.':
                grid[head_top + dy][start + dx] = char
    return grid


def picture(grid, scale=1):
    size = len(grid)
    image = Image.new('RGBA', (size, size))
    for y, line in enumerate(grid):
        for x, char in enumerate(line):
            if char != '.':
                image.putpixel((x, y), (*bytes.fromhex(COLORS[char]), 255))
    return image.resize((size * scale, size * scale), Image.Resampling.NEAREST)


def half_more(grid):
    """One and a half times larger. Pixels do not fit: three times larger with diagonals (Scale3x), then half of it."""
    size = len(grid)

    def at(x, y):
        return grid[y][x] if 0 <= x < size and 0 <= y < size else '.'

    large = [['.'] * (size * 3) for _ in range(size * 3)]
    for y in range(size):
        for x in range(size):
            a, b, c, d, e, f, g, h, i = (at(x + dx, y + dy) for dy in (-1, 0, 1) for dx in (-1, 0, 1))
            block = [e] * 9
            if b != h and d != f:
                block = [
                    d if d == b else e,
                    b if (d == b and e != c) or (b == f and e != a) else e,
                    f if b == f else e,
                    d if (d == b and e != g) or (d == h and e != a) else e,
                    e,
                    f if (b == f and e != i) or (h == f and e != c) else e,
                    d if d == h else e,
                    h if (d == h and e != i) or (h == f and e != g) else e,
                    f if h == f else e,
                ]
            for place, char in enumerate(block):
                large[y * 3 + place // 3][x * 3 + place % 3] = char
    return picture(large).resize((size * 3 // 2,) * 2, Image.Resampling.BOX)


def svg(grid, title):
    size = len(grid)
    paths = {}
    for y, line in enumerate(grid):
        x = 0
        while x < size:
            char, start = line[x], x
            while x < size and line[x] == char:
                x += 1
            if char != '.':
                paths.setdefault(char, []).append(f'M{start} {y}h{x - start}v1h-{x - start}z')
    lines = [f'<path fill="#{COLORS[char]}" d="{"".join(path)}"/>' for char, path in paths.items()]
    return '\n'.join([
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" shape-rendering="crispEdges">',
        f'<title>{title}</title>', *lines, '</svg>', '',
    ])


def save(name, title, tiny, small, normal):
    """Writes an icon in all its sizes: of 16, 24 and 32 pixels, and larger ones from the last."""
    folder = Path(__file__).resolve().parent
    large = half_more(normal)
    (folder / f'{name}.svg').write_text(svg(normal, title))
    for image in (picture(tiny), picture(small), large):
        image.save(folder / f'{name}-{image.width}.png', optimize=True)
    picture(normal, 8).save(folder / f'{name}.png', optimize=True)

    images = [picture(tiny), picture(small), picture(normal), large, picture(normal, 2), picture(normal, 4),
              picture(normal, 8)]
    images[-1].save(folder / f'{name}.ico', sizes=[image.size for image in images], append_images=images[:-1])
    big = [picture(normal, scale) for scale in (1, 2, 4, 8, 16, 32)]
    big[-1].save(folder / f'{name}.icns', append_images=big[:-1])


def main():
    # No room for a page.
    tiny = [list(f'{line}.') for line in SMALL_HEAD]
    small = draw(24, (2, 0, 22, 23), 5, SMALL_HEAD, 4, WEAVE[2:5])
    normal = draw(32, (4, 0, 28, 31), 5, HEAD, 4, WEAVE)
    save('plugin', 'Power Llama plugin', tiny, small, normal)


if __name__ == '__main__':
    main()
