# Stacked Bridges for SolidCraft

A counterbore or a nut trap that opens downwards on the print bed has a ceiling with a hole in it.
The printer bridges that ceiling, but the bridges have no ends over the hole, so the first layers
sag into it. Stacked bridges fix this with a few thin layers under the ceiling: the first layer
spans the whole pocket and leaves only a slot as wide as the hole, and each next layer is turned
and bridges across the slot below it, until the opening is a square, hexagon or octagon round the
hole. Every bridge rests on both ends, so the pocket prints without support. This plugin adds such
layers to existing pockets.

![A bar seen from below in SolidCraft: three M5 counterbores with the square, hexagon and octagon pattern, and an M3 nut trap with the hexagon pattern](docs/app-from-below.png)

![Close-up of the M5 counterbore with the hexagon pattern: three layers, each turned 60° against the one below](docs/app-hexagon-closeup.png)

## Use

**Model › Plugins › Stacked Bridges**, then click the ceiling of a pocket: the flat face
looking down round the hole. A wall of the pocket or of the hole works too. You can pick several
pockets in one go. One run is one undo step; each layer is a sketch and an extrude named
"Bridge layer 1", "Bridge layer 2" and so on in the timeline, with layer 1 printed first.

| Field | What it does |
|---|---|
| Pattern | Square, Hexagon, Octagon, or a sacrificial layer |
| Layer height | Your slicer's layer height; each bridge layer is one layer thick |
| Deepen the pocket | Keeps the seat of the screw head or nut where it was designed |
| First bridge direction | Turns the first bridge from its default |
| Print direction (up) | Which world axis points up on the print bed |

**Patterns.** *Square* (2 layers, 0° and 90°) is the lowest stack. *Hexagon* (3 layers, 60°
apart) and *Octagon* (4 layers: 0°, 90°, 45°, 135°) end closer round the hole, so the hole's first
round layer overhangs less. In a narrow pocket a layer's opening can reach the pocket's wall; it
is then cut off there. The *sacrificial layer* closes the hole for one layer just above the
ceiling instead: the whole ceiling prints as one bridge, and you push or drill the layer out after
printing.

![The layers drawn from below, each in its own shade: square, hexagon and octagon in an M5 counterbore, and a hexagon in an M3 nut trap](docs/patterns.png)

**Pockets.** A round counterbore or cavity, or a pocket with straight walls round the hole such as
a hexagon or square nut trap (any convex polygon). The pocket's outline and the hole's size are
read from the model. Where a chamfer or a round sits between the ceiling and the pocket's wall, the
layers take the ceiling's own outline, inside it. In a round pocket the hole need not sit in the
middle. In a round pocket the first bridge runs along X (along Y when X points up); in a
polygon pocket it runs from flat to flat, the shortest span, so a hexagon pattern in a hexagon nut
trap lines up with the nut. *First bridge direction* turns it from there.

**Deepen the pocket.** On (the default), the pocket is cut deeper by the layers' height and the
layers fill that height, so the screw head or nut sits exactly as deep as designed. Off, the
layers fill the top of the pocket as it is, and the seat moves down by their height.

![Deepen the pocket on and off, in section](docs/seat.png)

The plugin refuses a face that looks up (it prints on the layers below and needs no bridges), the
underside of the part, a face with no round hole going up from it or with more than one, a pocket
too shallow for the layers when it is not deepened, and a hole too short above the pocket when it
is.

For a new counterbore made with SolidCraft's **Hole** command, its *Bridge* option already adds
the square pattern. This plugin works on pockets that already exist, nut traps included, and adds
the hexagon, octagon and sacrificial layer.

## Install

In SolidCraft 0.53 or later: **File › Plugins… › Install from URL…** and paste
`MarkusReichart/solidcraft-stacked-bridges`, or download `stacked-bridges-<version>.zip` from the
latest release and use **Install plugin…**. The plugin asks for no folders, no network and no
command groups. SolidCraft offers new releases on the plugin's card.

## Build and test

The plugin is a Rust WebAssembly component built against SolidCraft's plugin interface
(`src/wit/plugin.wit`, `craft:plugin@0.2.0` from SolidCraft 0.53.0).

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools
cd src
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/stacked_bridges_src.wasm -o ../stacked-bridges/stacked-bridges.wasm
cd ..
solidcraft-cli plugin check stacked-bridges
solidcraft-cli plugin test stacked-bridges --require-cases
```

The package for a release is a zip of `stacked-bridges/plugin.json` and
`stacked-bridges/stacked-bridges.wasm` at its top level, named `stacked-bridges-<version>.zip`.

`stacked-bridges/tests/` holds 26 cases on three test designs: a block with an M3 and an M5
counterbore from the underside, a block with an M3 hexagon nut trap, and a block with three pockets
whose ceilings meet their walls in a chamfer or a round, one of them with its hole off the pocket's
axis. Each case that builds
checks the resulting volume against a value worked out in `src/expected.py` from the pockets'
geometry, not taken from a run: the openings' areas from closed forms where there are some (slot
across a circle, square, rhombus, hexagon, octagon), and otherwise from integrating the region's
vertical sections exactly, piece by piece; `python src/expected.py --write` writes the cases. The
other cases check that the plugin refuses what it should, with its message. The two drawings come
from `docs/make_figures.py`. The photos are SolidCraft's own model renders of an 80 × 22 × 10 mm
bar after four runs of the plugin, layer height 0.2 mm, pocket deepened; its volume matched the
value worked out beforehand to six decimal places (16063.139773 mm³).

## How it works

- **Finding the pocket.** `model.faces` and `model.edges` give the ceiling's edges and the face on
  the other side of each. The hole is the round wall going up from the ceiling; the faces going
  down from it are the pocket's walls, or a chamfer or round with the walls below it. The outline
  is the ceiling's outer edge: one circle, or straight edges that close round the hole. The
  pocket's depth and the hole's length come from the walls' areas. All picked pockets are read before the first change, because each
  feature renumbers the faces, and all are checked before any is changed.
- **The layers.** Layer k's opening is the part of the pocket inside slots 1 to k, each slot a band
  as wide as the hole through its axis, turned by the pattern's angle; it is cut to the pocket's
  outline, with arcs where the outline is round. With *Deepen the pocket* on, the openings are cut
  out of the solid above the ceiling, one layer each. With it off, the top of the pocket is first
  filled ("Bridge layers") and the openings are cut out of that.

Sizes are fixed numbers, not expressions: to change the bridges, undo them or delete their
features and run the plugin again.

## Licence

MIT, see [LICENSE](LICENSE).
