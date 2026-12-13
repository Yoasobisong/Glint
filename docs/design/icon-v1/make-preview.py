"""Compose a design preview from the real exported icons, not desktop screenshots."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont, ImageFilter
import numpy as np

ROOT = Path(__file__).resolve().parent
W, H = 1160, 780


def font(size, bold=False, chinese=False):
    if chinese:
        filename = "msyhbd.ttc" if bold else "msyh.ttc"
    else:
        filename = "seguisb.ttf" if bold else "segoeui.ttf"
    return ImageFont.truetype(str(Path("C:/Windows/Fonts") / filename), size)


def centered(text, cx, y, fill, text_font):
    width = draw.textlength(text, font=text_font)
    draw.text((cx - width / 2, y), text, font=text_font, fill=fill)


def panel(box, fill, rim):
    shadow = Image.new("RGBA", (W, H))
    ImageDraw.Draw(shadow).rounded_rectangle(
        (box[0], box[1] + 10, box[2], box[3] + 10), radius=30,
        fill=(22, 42, 72, 22))
    canvas.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(17)))
    draw.rounded_rectangle(box, radius=30, fill=fill, outline=rim, width=1)


def paste_icon(x, y, size):
    icon = Image.open(ROOT / f"glint-{size if size in (16, 24, 32, 48, 64, 128, 256, 512) else 512}.png").convert("RGBA")
    if icon.size != (size, size):
        icon = icon.resize((size, size), Image.Resampling.LANCZOS)
    canvas.alpha_composite(icon, (int(x), int(y)))


top = np.array([249, 251, 254], dtype=np.float32)
bottom = np.array([235, 240, 247], dtype=np.float32)
t = np.linspace(0, 1, H)[:, None, None]
rgb = np.repeat(((top * (1 - t) + bottom * t)).astype(np.uint8), W, axis=1)
canvas = Image.fromarray(rgb, "RGB").convert("RGBA")
draw = ImageDraw.Draw(canvas)
draw.text((52, 34), "Glint", font=font(54, True), fill="#172538")
draw.text((54, 104), "折光 G · 图标设计", font=font(22, chinese=True), fill="#67768a")
draw.text((865, 66), "ICON CONCEPT  /  01", font=font(16), fill="#708198")

# The dark and light presentation areas use the same unmodified alpha PNG.
panel((50, 164, 618, 715), "#101b2b", "#293a51")
panel((650, 164, 1110, 459), "#f8faff", "#d5dee9")
panel((650, 486, 1110, 715), "#162133", "#2d3c51")

draw.text((82, 186), "桌面应用", font=font(18, chinese=True), fill="#a3b7cf")
paste_icon(142, 245, 384)
centered("烟熏底座  /  蓝青折光", 334, 658, "#bdcce0", font(19, chinese=True))

draw.text((681, 185), "浅色背景", font=font(18, chinese=True), fill="#708199")
paste_icon(784, 219, 192)
tray_dark = Image.open(ROOT / "glint-tray-dark-24.png").convert("RGBA")
canvas.alpha_composite(tray_dark, (1052, 190))

draw.text((681, 508), "小尺寸", font=font(18, chinese=True), fill="#b4c4d9")
centers = [704, 781, 864, 952, 1050]
sizes = [16, 24, 32, 48, 64]
for cx, size in zip(centers, sizes):
    paste_icon(cx - size / 2, 598 - size / 2, size)
    centered(str(size), cx, 647, "#8397b1", font(15))

draw.text((985, 510), "托盘", font=font(15, chinese=True), fill="#96abc4")
tray_light = Image.open(ROOT / "glint-tray-light-24.png").convert("RGBA")
canvas.alpha_composite(tray_light, (1052, 511))

draw.text((53, 742), "原创矢量  ·  ICO / PNG / SVG  ·  尚未替换程序图标", font=font(15, chinese=True), fill="#77889e")
canvas.convert("RGB").save(ROOT / "preview.png")

# A pixel inspection sheet keeps 16–64 px images at their true size, next to
# an enlarged nearest-neighbor copy. This is a review artifact, not an asset.
audit = Image.new("RGB", (900, 440), "#eaf0f7")
ad = ImageDraw.Draw(audit)
for row, (bg, variant) in enumerate((("#142030", "light"), ("#f8fafc", "dark"))):
    y = row * 220
    ad.rectangle((0, y, 900, y + 220), fill=bg)
    label = "#b6c7dc" if row == 0 else "#455b76"
    for i, size in enumerate((16, 24, 32, 48, 64)):
        x = 22 + i * 178
        icon = Image.open(ROOT / f"glint-{size}.png").convert("RGBA")
        audit.paste(icon, (x, y + 26), icon)
        enlarged = icon.resize((96, 96), Image.Resampling.NEAREST)
        audit.paste(enlarged, (x + 64, y + 16), enlarged)
        tray = Image.open(ROOT / f"glint-tray-{variant}-{size}.png").convert("RGBA")
        audit.paste(tray, (x, y + 144), tray)
        ad.text((x, y + 117), f"{size}px / 96px inspection", font=font(11), fill=label)
audit.save(ROOT / "small-size-check.png")
print(f"Preview: {ROOT / 'preview.png'}")
