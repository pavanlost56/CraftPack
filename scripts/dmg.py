"""Finder layout for dmgbuild. Run from the project root."""
from PIL import Image, ImageDraw, ImageFont

format = "UDZO"
files = ["target/CraftPack.app"]
symlinks = {"Applications": "/Applications"}
icon = "assets/CraftPack.icns"
window_rect = ((180, 160), (600, 340))
icon_locations = {"CraftPack.app": (147, 176), "Applications": (453, 176)}
icon_size = 108
text_size = 14
show_toolbar = show_status_bar = show_sidebar = False
background = "target/install.png"
canvas = Image.new("RGB", (600, 340), "#f2f6ff")
draw = ImageDraw.Draw(canvas)
font = "/System/Library/Fonts/Helvetica.ttc"
draw.text((300, 55), "Install CraftPack", font=ImageFont.truetype(font, 28, index=1),
          anchor="mm", fill="#142858")
draw.line((261, 176, 338, 176), "#285ee9", width=5)
draw.line([(319, 157), (338, 176), (319, 195)], "#285ee9", width=5)
draw.text((300, 292), "Drag CraftPack to Applications", anchor="mm",
          font=ImageFont.truetype(font, 16), fill="#314b78")
canvas.save(background)
