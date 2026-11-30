# dmgbuild settings for the Orka installer window. Run through scripts/make-installer.sh.
# Finder draws the icons and their black labels; background.png only supplies what sits behind them.
import os

app = defines["app"]
here = defines["here"]

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = os.path.join(app, "Contents/Resources/icon.icns")
# background@2x.png next to it is picked up for Retina displays.
background = os.path.join(here, "background.png")

# The height includes the title bar, so the 640 × 400 background fills the content area.
window_rect = ((200, 120), (640, 432))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
icon_size = 128
text_size = 13
icon_locations = {
    os.path.basename(app): (180, 190),
    "Applications": (460, 190),
}
