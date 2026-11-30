# spid3err--opus

**spider-paint in a terminal, in Rust, with no dependencies.** A Rust challenge by Claude Opus 5.5 (Medium): the terminal
version of [spider-paint](https://github.com/Pengeszikra/spider-paint) **v26.11.26003**, rewritten on nothing but the
standard library. It needs no Chrome, no Deno, no WebGPU and no crates (`[dependencies]` is empty).

```sh
cargo build --release
./target/release/spid3err                 # the globe
./target/release/spid3err bridge          # a scene of the model library 3draft-models, or a .3draft / .scene.json file
./target/release/spid3err stars           # a star map
./target/release/spid3err --md README.md  # markdown in colour, as spider-paint -md prints it
./target/release/spid3err globe --once --cols 100 --rows 30   # one frame to stdout
```

Inside: **?** is the help (markdown, in colour), **Enter** opens the box for a name or a `/command`, **Ctrl+C** quits.

## What it does

- **The picture**: 3Draft scene files drawn in software: perspective, near-plane clipping, a depth buffer, a key light,
  see-through materials (the pointer still feels them; **O** lets it through), emit and **glow** (emitting faces light what is near them, C; **L** turns the light off: only what glows shows, as the scene's `view` says), dark lines at the silhouette and at folds with `/outline`; drawn twice as fine and averaged down (once a pixel while the camera moves, ~60 frames a second), shown
  two pixels a cell (`▀`, 24-bit colour). Only the cells that changed are written. A star map (`stars`) is drawn as
  points, as bright as each looks from where you are.
- **Flying**, as in spider-paint: W A S D R F are speed steps, Space stops, the arrows and a drag turn the view, T / Tab /
  the right button / a name in the box choose a **target**, and then W A S D R F orbit it (ω on the status line).
- **Building**: click / B select, **G** move (X Y Z axis, typed metres), **S** size, **M** puts the brush down standing
  on the face under the cross, **Ctrl+D** copy, **Shift+X** delete, **O** see-through, **/** alone, **P** the palette
  (metal, rough, alpha, emit, soft), **I** pick a material, **Ctrl+click** paint, **U / Shift+U** undo and redo.
- **Edit mode (Q)**: points, lines and faces (1 2 3), select by click, **A** all, **G R S** with axes and typed values,
  **E** extrude, **F** fill, **N** flip, **Shift+X** delete. Q on empty space makes a 1 m cube to edit.
- **Markdown**: `--md` (files, stdin, code files as one coloured block, PNG/GIF pictures in half blocks, `--plain`),
  the help panel and `/md file` all use the same reader and code colours as spider-paint's `src/md`.
- **Scenes**: only the globe and the star map are inside the program, as in spider-paint; `/l` alone opens a list of them and the shared model library
  [3draft-models](https://github.com/Pengeszikra/3draft-models) (fetched with the system's `curl`, kept in
  `~/.cache/spid3err/3draft-models` for offline use); type to find, Enter opens. `/l lark` or `spid3err UP-Explorer-deployed` load one by name.
- **Commands**: `/l` `/merge` `/new` `/w` `/ls` `/fit` `/view` `/rot` `/mat` `/fov` `/outline` `/store` `/keep` `/md`
  `/help word` `/q`, with a history (↑ ↓) kept between runs.

## Speed

Measured on the same machine as [spi3derr--gpt6](https://github.com/Pengeszikra/spi3derr--gpt6) (Linux x86-64), orbiting
the globe (T, D D) in a pseudo-terminal, frames written a second:

| terminal | spid3err--opus | spi3derr--gpt6 |
|---|---:|---:|
| 120 × 42, globe | 62 | 47 |
| 240 × 72, globe | 62 | 34 |
| 240 × 72, UP-Explorer-deployed | 62 | 47 |

A still frame of the globe (picture only, 120 × 40, twice as fine) takes ~2.7 ms
(`cargo test --release frame_bench -- --ignored --nocapture`, `BENCH_SIZE=240x70` for another size). What makes it fast:
every point is turned and projected once per object (not per face), faces wholly off the picture are skipped, nothing
is allocated per face, the palette is looked up once per run of faces of one material, the triangle's edge functions
are stepped along the row, the see-through faces are felt by the pointer in the same pass that blends them, and the
loop takes the frame's own time off its 16 ms wait. `SPID3ERR_KERNEL=1` draws with the HEXAW rasterizer instead.

## Bonus 1: turning outside Q

spider-paint turned points in the edit mode; whole objects could only be turned as a box selection. Here **R** is a tool
for objects, with the same feel as G and S:

- a **ring** in the colour of the axis, the swept arc and the spokes show the turn while it happens;
- the pointer turns it round the pivot (anticlockwise as you see it is anticlockwise for the object), **Shift** snaps
  to 15°, **← →** 15° (Shift 1°), **↑ ↓** 90°, or **type the degrees**;
- **X Y Z V** choose the axis (Y, the vertical, first), **C** the pivot: the foot of them all, their centre, **each its
  own foot**, or the point under the cross;
- **,** **.** turn 15° at once and **<** **>** 90° (each object round its own foot), `/rot -45 x centre` by command;
- every turn is computed from the points as they were when it started (Rodrigues), so it is exact and one undo step.

## Bonus 2: a store that keeps

The store (**7**, a pane on the left with a turning preview) is a **folder of 3Draft files** instead of a second scene
in the page:

- **K** (or `/store add name #tag`) keeps the selection; Enter in the store makes a model the **brush** for M;
- a model's id is the **hash of its content** with its foot moved to the origin: the same model is kept once, a
  different one under a used name becomes `name 2`;
- files are written to a temporary name and **renamed** (never half a file), and `index.json` is only a cache that
  **heals**: model files it does not list come back, entries whose file is gone are dropped;
- find by words in names and **tags**, rename, tag, remove (Delete twice), use counts, sizes in metres;
- spider-paint's timber stock (lath, board, plank, beam, plywood) and a few solids are built in.

The folder: `$SPID3ERR_STORE`, else `$XDG_DATA_HOME/spid3err/store`, else `~/.local/share/spid3err/store`
(`--store DIR`, `--no-store`).

## Inside

| File | What |
|---|---|
| `src/json.rs` | JSON reader and writer (keys keep their order) |
| `src/math.rs`, `src/mesh.rs` | vectors, Rodrigues, meshes, Newell normals, instancing (the engine's `instantiate`) |
| `src/scene.rs` | 3Draft scene files: palette, objects, prototypes, sky scenes; save |
| `src/render.rs` | the software renderer |
| `src/edit.rs` | extrude, delete, fill, flip, transforms, putting a model down on a surface |
| `src/store.rs` | the store |
| `src/term.rs` | raw mode, the size (ioctl), keys and SGR mouse, the changed-cells writer |
| `src/md/` | markdown and code colours (spider-paint's `src/md`, shared with markrush) |
| `src/help.rs`, `help/*.md` | the help panel; the help is built into the binary |
| `src/app.rs`, `src/view.rs` | the program and its screen |

`cargo test` runs 37 tests: the parsers, the renderer, the geometry, the store on disk (restart, a lost index, the same
model twice) and the program driven by keys and clicks (select, turn, take back, extrude, keep and put down).

## Not ported

The parts of spider-paint that need a browser or a GPU, or are large tools of their own: WebGPU / WebGL2 light, VR,
stories and their player, screens (iframes), text (Y), sketch, saw, bevel, lathe, mirror, loop cut, boolean, pose mode,
joints, the MCP workshop.
