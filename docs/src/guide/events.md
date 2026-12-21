# Compiler events

Every stage reports its decisions as structured events: what it parsed, the
type it gave each name and why, how each value is represented in Rust, which
bindings it used, and what it generated.

```console
$ pyxidize check examples/accepted/globals.py --events -
{"event":"parsing_completed","file":"examples/accepted/globals.py","statements":6,"functions":2,"lines":16}
{"event":"type_resolved","subject":"global","scope":"<module>","name":"counter","ty":"int","location":{"line":2,"column":1},"reason":"inferred from integer literal at line 2, column 11"}
...
{"event":"representation_selected","subject":"global counter","representation":"Option<i64> field of Globals","reason":"a function uses it, so it lives in shared state; reading it before assignment raises NameError at run time, as in Python 1.0.1","location":{"line":2,"column":1}}
```

`--events -` writes to standard output (and moves the CLI's own messages to
standard error). `--events FILE` writes to a new file and refuses to
overwrite one.

## Event kinds

| Event | When |
|---|---|
| `parsing_completed` | The source parsed: statement, function and line counts. |
| `unsupported_construct` | A construct outside the profile, with its code and location. |
| `type_resolved` | A global, parameter, local or function result got its type, with the reason. |
| `function_analysis_completed` | A function's signature and number of locals. |
| `binding_resolved` | A Rust binding is used, with its Rust path and signature. |
| `representation_selected` | How a type or a global is represented in Rust, and why. |
| `generation_completed` | The project's package name, files, Rust line count and mapped statements. |

The JSON format is
[`schemas/event.jtd.json`](https://github.com/compiler-foundry/pyxidize/blob/main/schemas/event.jtd.json).

## In the library

Stages take an `Observer` by generic parameter:

- `NoopObserver` ignores events;
- `CollectingObserver` keeps them in memory (useful in tests and tools);
- `JsonLinesObserver` writes one JSON object per line to any `Write`.

Events are not stored anywhere, and generated programs do no tracing.
