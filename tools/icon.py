# icon.py [sheet.png]: draws the program's icon, a drop of blood on a black blueprint, into crates/bck-app/assets.
# Needs Pillow. Small sizes get fewer and stronger lines. The sheet shows all of them side by side.
import math, os, sys
from PIL import Image, ImageChops, ImageDraw, ImageFilter

N = 1024
OUT = os.path.join(os.path.dirname(__file__), "../crates/bck-app/assets/")
CX, CY, R, TIP = 512, 606, 262, 128  # the round part of the drop and its tip
LINE = (205, 208, 222)


def mask(draw):
    m = Image.new("L", (N, N), 0)
    draw(ImageDraw.Draw(m))
    return m


def grad(a, b):
    g = Image.new("RGB", (1, N))
    for y in range(N):
        t = y / (N - 1)
        g.putpixel((0, y), tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3)))
    return g.resize((N, N))


def light(x, y, r, strength):
    """A soft round light."""
    small = Image.new("L", (128, 128))
    small.putdata([round(255 * strength * max(0, 1 - math.hypot(i % 128 * 8 - x, i // 128 * 8 - y) / r) ** 2) for i in range(128 * 128)])
    return small.resize((N, N), Image.BICUBIC)


def drop():
    """A circle below, two curves that meet above."""
    a0 = math.radians(-28)
    end = (CX + R * math.cos(a0), CY + R * math.sin(a0))
    d = math.radians(-118)
    p = [(CX, TIP), (CX + R * .10, TIP + (CY - TIP) * .30), (end[0] + math.cos(d) * R * .62, end[1] + math.sin(d) * R * .62), end]
    side = []
    for i in range(61):
        t, u = i / 60, 1 - i / 60
        side.append(tuple(u**3 * p[0][k] + 3 * u * u * t * p[1][k] + 3 * u * t * t * p[2][k] + t**3 * p[3][k] for k in (0, 1)))
    arc = [(CX + R * math.cos(a), CY + R * math.sin(a)) for a in (a0 + (math.pi - 2 * a0) * i / 120 for i in range(1, 121))]
    return side + arc + [(2 * CX - x, y) for x, y in reversed(side)]


def icon(size):
    out = Image.new("RGBA", (N, N))
    tile = mask(lambda d: d.rounded_rectangle((40, 40, N - 40, N - 40), 210, fill=255))
    paper = grad((15, 15, 19), (4, 4, 6))
    paper.paste(Image.new("RGB", (N, N), (92, 94, 108)), (0, 0), light(850, 130, 900, .8))

    def ink(strength, draw):
        """Lines, stronger where the light falls."""
        m = mask(draw).point(lambda v: round(v * strength))
        m = ImageChops.multiply(m, ImageChops.add(Image.new("L", (N, N), 150), light(830, 150, 1000, .5)))
        paper.paste(Image.new("RGB", (N, N), LINE), (0, 0), m)

    px = N / size  # one pixel of the finished icon
    grid = lambda step, w: lambda d: [d.line(l, fill=255, width=round(w)) for i in range(-9, 10) for l in (((512 + i * step, 0), (512 + i * step, N)), ((0, 512 + i * step), (N, 512 + i * step))) if 40 < 512 + i * step < N - 40]
    if size >= 96:
        ink(.11, lambda d: [d.line(l, fill=255, width=round(max(3, px))) for i in range(-15, 16) for l in (((512 + i * 32, 0), (512 + i * 32, N)), ((0, 512 + i * 32), (N, 512 + i * 32)))])
        ink(.21, grid(128, max(4, px)))
        w = round(max(6, px * 1.2))

        def ticks(d):  # a ruler along the top and the left
            for i in range(-10, 11):
                far = 40 + (46 if i % 4 == 0 else 26)
                d.line(((512 + i * 32, 40), (512 + i * 32, far)), fill=255, width=w)
                d.line(((40, 512 + i * 32), (far, 512 + i * 32)), fill=255, width=w)
        ink(.55, ticks)
        ink(.7, lambda d: [d.line(l, fill=255, width=w) for x, y in ((832, 256), (192, 320), (864, 832)) for l in (((x - 24, y), (x + 24, y)), ((x, y - 24), (x, y + 24)))])
    elif size >= 40:
        ink(.24, grid(128, px))
    elif size >= 24:
        ink(.2, grid(192, px))

    out.paste(paper, (0, 0), tile)
    b = 12 if size >= 48 else round(px * .8)
    edge = ImageChops.subtract(tile, mask(lambda d: d.rounded_rectangle((40 + b, 40 + b, N - 40 - b, N - 40 - b), 210 - b, fill=255)))
    out.paste(grad((112, 113, 126), (48, 48, 56)), (0, 0), edge)

    shape = mask(lambda d: d.polygon(drop(), fill=255))
    glow = shape.filter(ImageFilter.GaussianBlur(56)).point(lambda v: round(v * .42))
    out.paste(Image.new("RGB", (N, N), (173, 36, 64)), (0, 0), ImageChops.multiply(glow, tile))
    blood = grad((240, 84, 110), (126, 16, 42))
    blood.paste(Image.new("RGB", (N, N), (255, 150, 165)), (0, 0), light(420, 560, 380, .22))
    out.paste(blood, (0, 0), shape)
    return out.resize((size, size), Image.LANCZOS)


sizes = [256, 128, 64, 48, 32, 24, 20, 16]
all_of_them = [icon(s) for s in sizes]
all_of_them[0].save(OUT + "icon.ico", append_images=all_of_them[1:], sizes=[(s, s) for s in sizes])
all_of_them[0].save(OUT + "icon.png")
if len(sys.argv) > 1:
    icon(512).save(sys.argv[1].replace(".png", "-large.png"))
    sheet = Image.new("RGB", (760, 280), (32, 32, 36))
    x = 10
    for i in all_of_them:
        sheet.paste(i, (x, (280 - i.height) // 2), i)
        x += i.width + 14
    sheet.save(sys.argv[1])
