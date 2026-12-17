import os

app = defines["app"]
app_name = os.path.basename(app)

format = "ULMO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = "assets/app-icon/sanson.icns"
background = "assets/dmg/background.png"

window_rect = ((160, 140), (660, 420))
icon_size = 128
text_size = 14
icon_locations = {app_name: (170, 193), "Applications": (490, 193)}
