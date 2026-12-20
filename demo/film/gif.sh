#!/bin/sh
# gif.sh <in.mp4> <out.gif> [width] [fps] : the README's gif from the film's
# mp4 (docs/media/ceek-film.gif is 960 wide at 12 fps), one 96-colour palette
# made from the whole film, Bayer-dithered.
set -eu
in=$1; out=$2; w=${3:-960}; fps=${4:-12}
f="fps=$fps,scale=$w:-1:flags=lanczos"
ffmpeg -v error -y -i "$in" -vf "$f,split[a][b];[a]palettegen=max_colors=96:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle" "$out"
ls -l "$out"
