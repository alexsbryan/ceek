#!/bin/bash
# vendor.sh : fetch, once, the two outside things the film uses, so it then
# runs with no network: deck.gl 9.1.14 (the map) and the Inter and Inter Tight
# fonts (latin subset), into vendor/. Run it again only to refresh them.
set -eu
cd "$(dirname "$0")"
mkdir -p vendor/fonts
curl -sSfL https://unpkg.com/deck.gl@9.1.14/dist.min.js -o vendor/deck.gl-9.1.14.min.js
# Google serves woff2 to a modern browser's user agent; keep only the latin blocks.
UA='Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0'
curl -sSfL -A "$UA" 'https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600&family=Inter+Tight:wght@500;600&display=swap' -o vendor/fonts/google.css
awk '/^\/\* latin \*\//{keep=1} /^\/\* /&&!/^\/\* latin \*\//{keep=0} keep' vendor/fonts/google.css > vendor/fonts/latin.css
: > vendor/fonts/fonts.css
grep -o 'https://fonts.gstatic.com/[^)]*' vendor/fonts/latin.css | sort -u | while read -r url; do
  name=$(basename "$url")
  curl -sSfL "$url" -o "vendor/fonts/$name"
done
sed 's#https://fonts.gstatic.com/[^)]*/\([^/)]*\.woff2\)#fonts/\1#g' vendor/fonts/latin.css > vendor/fonts.css
rm vendor/fonts/google.css vendor/fonts/latin.css vendor/fonts/fonts.css
ls -la vendor vendor/fonts
