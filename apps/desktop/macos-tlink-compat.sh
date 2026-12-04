#!/bin/sh
set -eu

# Older casks and Tray Link's installed wrapper use the architecture-specific paths.
launcher=$0
while [ -L "$launcher" ]; do
  link=$(/usr/bin/readlink "$launcher")
  case $link in
    /*) launcher=$link ;;
    *) launcher=$(/usr/bin/dirname "$launcher")/$link ;;
  esac
done
exec "$(/usr/bin/dirname "$launcher")/../MacOS/tlink" "$@"
