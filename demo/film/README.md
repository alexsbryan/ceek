# The film

The ceek film (`docs/media/ceek-film.mp4`, and the README's gif) is this
folder: one page, `index.html`, that plays the five cases from data the
systems wrote, and `record.mjs`, which renders it to video frame by frame.
Nothing in the picture is drawn by hand from numbers typed in: every figure
and quotation is a system's own output, its audit, or the public record it
read (the sources are listed by case at the top of the page's script).
`docs/TUTORIAL.md` rebuilds each case's record from its public source.

| File | What it is |
|---|---|
| `index.html` | the film: scenes, captions, cards, and the drawing for each case |
| `data/map.json` | case 1: the map door's `/map.json` over the QUIC record |
| `data/congress.json` | case 3: trades and speeches by date, from the ceek door over the 119th Congress record |
| `data/sep.json` | case 5: every SEP claim's place and region, and the Chinese Room answer with its cited quotes and its check (`sep-data.sh`) |
| `build.sh` | wraps `data/*.json` as `data/*.js`, so the page opens from disk with no server |
| `vendor.sh` | fetches deck.gl 9.1.14 and the Inter fonts into `vendor/`, once (they are committed) |
| `record.mjs` | renders the page to an MP4 in headless Chromium, every frame drawn at its exact time |
| `gif.sh` | the README's gif from the MP4 |

Cases 2 and 4 are drawn from figures in the page itself, each named with its
source (llama.cpp at d0a6dfeb and its evidence ledger; cityhall's San
Francisco page of 14 November 2026).

The film is a recording. Its pictures, live, for any record you install, are
pages the door serves (`ceek mcp --listen ...`): `/map` (case 1), `/explore`
(the timelines, rows of days and squares of cases 2 to 4, drawn from the
door's `documents` tool; `tutorial/congress/explore.sh` opens case 3's three)
and `/claims/<record>/` (case 5). See docs/TUTORIAL.md, "Seeing a record".

## Watch it

```sh
demo/film/build.sh            # then open demo/film/index.html in a browser
```

## Render it

Needs Node 20+, ffmpeg with OpenH264, and a Chromium (Playwright's cached
build, or `CHROME=/path/to/chrome`).

```sh
demo/film/build.sh
node demo/film/record.mjs docs/media/ceek-film.mp4      # 1920x1200, 30 fps, 1.25x
demo/film/gif.sh docs/media/ceek-film.mp4 docs/media/ceek-film.gif
```

`record.mjs` takes `SPEED`, `FPS`, `WIDTH`, `HEIGHT`, `SCALE` and `FROM`/`TO`
(film seconds) from the environment. In software WebGL (SwiftShader) the
whole film took 68 minutes on 2026-12-19, most of it case 5's 178,002 points.

## Refresh the data

- Case 1: `demo/film/build.sh refresh` pulls `map.json` from a running map
  door (`MAP_DOOR`, default `http://127.0.0.1:28904`).
- Case 5: `demo/film/sep-data.sh <claims map folder> <check.json>`, from the
  map and the answer's check that `tutorial/sep/map.sh` writes
  (`~/ceek-tutorial/sep/map` and `~/ceek-tutorial/sep/chinese-room.answer.json.check.json`).
  A new map places the same claims a little differently, which is why the
  film keeps its own `data/sep.json`.
