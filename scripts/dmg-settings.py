# dmgbuild settings for nu-shell's install disk image. Used by make-dmg.sh:
#
#   dmgbuild -s scripts/dmg-settings.py -D app=... -D background=... -D icon=... nu-shell out.dmg
#
# Positions are in points from the top left of the window. They match the
# arrow and text drawn by scripts/make-dmg-background.swift.
import os

app = defines["app"]
appname = os.path.basename(app)

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = defines["icon"]
background = defines["background"]

show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
sidebar_width = 180
window_rect = ((100, 100), (660, 400))
default_view = "icon-view"
show_icon_preview = False
include_icon_view_settings = "auto"
include_list_view_settings = "auto"
arrange_by = None
grid_offset = (0, 0)
grid_spacing = 100
scroll_position = (0, 0)
label_pos = "bottom"
text_size = 12
icon_size = 128

icon_locations = {
    appname: (165, 200),
    "Applications": (495, 200),
}
