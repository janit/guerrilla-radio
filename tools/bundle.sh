#!/usr/bin/env bash
# Makes each page a folder of its own in dist/, with the shared code copied in next to it, ready to put on any web
# server (HTTPS, for the microphone): dist/guerrilla-radio/ and dist/thriftshop/.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
rm -rf "$here/dist"
for page in guerrilla-radio thriftshop; do
 out="$here/dist/$page"
 mkdir -p "$out"
 cp "$here/$page/"* "$out/"
 cp "$here/muzak.js" "$here/pack.js" "$out/"
 [ "$page" = thriftshop ] && cp "$here/tro.js" "$here/art.js" "$out/"
 # the shared code is next to the page now, not one folder up
 sed -i.bak -E "s#'\.\./(muzak|pack|tro|art)\.js'#'./\1.js'#g" "$out/index.html" "$out/$page-sw.js"
 rm -f "$out/"*.bak
 echo "dist/$page: $(ls "$out" | wc -l | tr -d ' ') files"
done
