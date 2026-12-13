from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parent
board = Image.new('RGB', (1320, 650), '#f2f4f7')
draw = ImageDraw.Draw(board)
latin = ImageFont.truetype('C:/Windows/Fonts/seguisb.ttf', 40)
heading = ImageFont.truetype('C:/Windows/Fonts/msyhbd.ttc', 26)
body = ImageFont.truetype('C:/Windows/Fonts/msyh.ttc', 18)
draw.text((54, 26), 'Glint', font=latin, fill='#16202d')
draw.text((57, 82), '第二轮 · 不做字母标', font=body, fill='#718094')

items = [
    ('01-floating-island', '01  浮岛', '胶囊轮廓，一线微光'),
    ('02-prism', '02  光棱', '浅色底座，折光晶体'),
    ('03-glass-panels', '03  叠光', '悬浮玻璃，双层交叠'),
]
for i, (name, title, subtitle) in enumerate(items):
    center = 220 + i * 440
    icon = Image.open(root / f'{name}-512.png').convert('RGBA')
    icon = icon.resize((344, 344), Image.Resampling.LANCZOS)
    board.paste(icon, (center - 172, 142), icon)
    w = draw.textlength(title, font=heading)
    draw.text((center - w/2, 516), title, font=heading, fill='#253142')
    w = draw.textlength(subtitle, font=body)
    draw.text((center - w/2, 558), subtitle, font=body, fill='#718094')
draw.text((55, 612), '仅图标方向预览，未替换程序。', font=body, fill='#8895a6')
board.save(root / 'preview.png')
print(root / 'preview.png')
