#!/usr/bin/env python3
"""Draws the icon of themes, the `.poncho` files: a page woven as the poncho of Llamelody, with its fringe.

Writes the same files as plugin.py, whose page and colors it takes, next to itself. Needs Pillow.
"""
from plugin import COLORS, draw, save

# Between the threads of the fringe.
COLORS['m'] = '3d0311'


def near(x, period):
    """How far the closest middle of a pattern is."""
    return abs((x + period // 2) % period - period // 2)


def diamonds(radius, period):
    def color(x, y):
        away = near(x, period) + abs(y - radius)
        if away <= max(radius - 3, 0):
            return 'Y'
        return 'r' if away < radius else 'f' if away == radius else 'n' if away == radius + 1 else 'T'
    return 2 * radius + 1, color


def steps(height, period):
    return height, lambda x, y: 'T' if near(x, period) <= y else 'n'


def stitches():
    return 1, lambda x, _: 'n' if x % 2 else 'T'


def plain(color):
    return 1, lambda *_: color


def fringe(height, half, width, colors):
    """`half`: of the page. `width`: of a thread. `colors`: of each one. Only the pink ones reach the edge."""
    def color(x, y):
        thread, part = divmod(x + half, width + 1)
        if part == width or (colors[thread] != 'l' and y == height - 1):
            return 'm'
        return colors[thread]
    return height, color


def weave(size, page, fold, top, bands):
    """`page`: as in plugin.py. `bands`: one under the other from `top`, each with its height and its colors, from
    the middle of the page and its own first line."""
    grid = draw(size, page, fold, ['.'], top, [])
    left, _, right, bottom = page
    middle = (left + right) // 2
    for height, color in bands:
        for y in range(height):
            for x in range(left + 1, right):
                grid[top + y][x] = color(x - middle, y)
        top += height
    assert top == bottom
    return grid


def main():
    line = plain('Y')
    tiny = weave(16, (2, 0, 14, 15), 3, 4, [
        line, diamonds(2, 6), line, stitches(), line, fringe(2, 5, 2, 'lffl'),
    ])
    small = weave(24, (2, 0, 22, 23), 5, 6, [
        line, steps(2, 6), line, diamonds(3, 8), line, stitches(), line, fringe(3, 9, 1, 'lYlfllflYl'),
    ])
    normal = weave(32, (4, 0, 28, 31), 5, 6, [
        line, steps(3, 6), line, plain('d'), line, diamonds(4, 10), line, plain('d'), plain('f'), stitches(), line,
        fringe(4, 11, 2, 'lYlfflYl'),
    ])
    save('poncho', 'Power Llama theme', tiny, small, normal)


if __name__ == '__main__':
    main()
