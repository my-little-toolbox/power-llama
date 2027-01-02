#!/usr/bin/env python3
"""Draws the icon of themes, the `.poncho` files: the red poncho of Llamelody, with its woven band.

Writes the same files as plugin.py, whose colors it takes, next to itself. Needs Pillow.
"""
from plugin import WEAVE, save

# The band, where there is less room.
SMALL_WEAVE = ['YYYY', 'TnfT', 'nTTn', 'TnfT', 'YYYY']
TINY_WEAVE = ['YYYY', 'TTnf', 'YYYY']


def poncho(size, top, neck, shoulder, wide, band, weave, hem, fringe):
    """`neck`: half of the opening, and its depth. `shoulder`: half of the width at the top, and how fast it grows.
    `wide`: half of the largest width. `band`, `hem`: their first line. `fringe`: its height."""
    grid = [['.'] * size for _ in range(size)]
    middle = size // 2
    opening, depth = neck
    start, slope = shoulder

    def half(y):
        return min(wide, round(start + (y - top) * slope))

    for y in range(top, hem):
        for x in range(middle - half(y), middle + half(y)):
            side = x - middle if x >= middle else middle - 1 - x
            # How far below the edge of the opening, which is a V.
            under = (y - top) - depth * (1 - side / opening) if side < opening else 99
            row = y - band
            if under < 0:
                char = 'n'
            elif under < 1.2:
                char = 'Y'
            elif 0 <= row < len(weave):
                line = weave[row]
                char = line[(x - middle) % len(line)]
            elif side == half(y) - 1 and y < band:
                char = 'l'
            elif y >= hem - 1:
                char = 'd'
            else:
                char = 'r'
            grid[y][x] = char
    for y in range(hem, hem + fringe):
        for x in range(middle - half(hem), middle + half(hem)):
            if (x - middle) % 3 != 2:
                grid[y][x] = 'Y' if (x - middle) % 3 == 0 else 'f'
    # An outline around everything.
    filled = [[char != '.' for char in line] for line in grid]
    for y in range(size):
        for x in range(size):
            around = ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1))
            if not filled[y][x] and any(0 <= a < size and 0 <= b < size and filled[b][a] for a, b in around):
                grid[y][x] = 'K'
    return grid


def main():
    tiny = poncho(16, 2, (3, 3), (4, 0.7), 7, 8, TINY_WEAVE, 12, 2)
    small = poncho(24, 2, (4, 5), (6, 0.5), 11, 12, SMALL_WEAVE, 19, 3)
    normal = poncho(32, 3, (5, 7), (7, 0.55), 15, 16, WEAVE, 26, 3)
    save('poncho', 'Power Llama theme', tiny, small, normal)


if __name__ == '__main__':
    main()
