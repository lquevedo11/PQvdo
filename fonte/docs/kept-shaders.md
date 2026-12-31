# Kept shaders

the base converts each of the title's shaders once and keeps the result on the player's PC. An
update keeps them all, except those it names. This page is for whoever changes the converter
(`crates/base-shader`).

What decides whether a kept shader is made again:

| | Made again |
|---|---|
| `CONVERTER` in `crates/base-shader/src/revision.rs` raised | every shader |
| a program named in `crates/base-shader/kept/programs.txt`, or its number raised | that one |
| a rule by hash added, changed or removed (`emit/by_hash`) | the programs it applies to |
| our own code for a program changed (`shaders/replace`) | none; the pipelines that use it are |
| a translation switch, or a card that needs other code | the set made for it, kept beside the others |

A pipeline is made again when one of its shaders came out different, and all of them with a new
graphics driver or card.

## Starting after an update

`base.exe` makes the pack of all programs (`native/render.pack`) before the first start. After an update it takes over
every program the update didn't change and converts only the others: those it names
(`crates/base-pack`, `anew`), or all where the pack's version or `CONVERTER` was raised. How the pack is made is in
[MAKING_THE_PACK.md](../native/docs/MAKING_THE_PACK.md).

## After a change of the converter

The test `kept` in `crates/base-shader` fails, because players would go on using what the old
converter made. Before the change, once:

```
base shader-prints <pipelines folder>/created-shaders.bin before.txt
```

After it:

```
base shader-prints <pipelines folder>/created-shaders.bin after.txt --against before.txt --kept crates/base-shader/kept
```

It converts every collected shader for four kinds of card, names those that come out different in
`programs.txt`, and settles the test. If most changed, it asks for `CONVERTER` to be raised.

Only shaders in the collected list can be named. If a change mends a fault that shaders outside
it may have too, raise `CONVERTER`.
