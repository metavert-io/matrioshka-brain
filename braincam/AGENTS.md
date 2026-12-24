# Notes for agents

This project uses Daedala: scenes in scenes/ are graphs of ops, checked by their asserts.

- Find and read an op before using it: `npx daedala find <words>`, `npx daedala describe <op>`. Unknown settings are errors.
- Run `npx daedala test scenes` after every change; add `--json` for machine-readable output.
- Look at what you made: `npx daedala inspect <scene> <node>` (numbers), `npx daedala render <scene> <node>` (a PNG).
- In wrangle, fieldwrangle and generate code, put constants in params (they are in the cache key; captured values are not).
- One stage per function, wrapped in g.once(key, ...), so later stages can build on it.
- Put known answers in asserts (formulas, conservation, reference data); mark understood failures known: 'date: why'.
