#!/bin/sh
set -e

# Start a virtual framebuffer so GTK/WebKit has a display to draw on.
Xvfb :99 -screen 0 1280x800x24 -nolisten tcp &
export DISPLAY=:99

# Give Xvfb a moment to initialise before starting x11vnc or the app.
sleep 1

# Expose the framebuffer over VNC (no password, port 5900) so you can connect
# with any VNC client: open vnc://localhost:5900
x11vnc -display :99 -forever -nopw -rfbport 5900 -quiet &

exec /usr/local/bin/lumen
