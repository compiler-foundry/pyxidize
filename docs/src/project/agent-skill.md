# Agent skill

The repository ships an [Agent Skill](https://agentskills.io) for AI coding
agents: `skills/pyxidize-primer`. A *primer* is a short introduction that
gets you started; this one gives an agent what it needs to write, check and
compile Python 1.0.1 programs with Pyxidize, read its diagnostics, declare
bindings, and change Pyxidize itself.

```text
skills/pyxidize-primer/
├── SKILL.md                     short entry point with frontmatter
├── references/
│   ├── language.md              the accepted language and its semantics
│   ├── diagnostics.md           codes, causes and fixes
│   ├── bindings.md              declaring Rust functions
│   ├── library-and-events.md    the library API, events, generated code
│   └── contributing.md          changing the code base
└── examples/                    ready-to-adapt programs and a bindings file
```

`SKILL.md` stays short and points to the reference files, so an agent loads
the details only when it needs them.

## Installing it

Copy or link the folder where your agent looks for skills. For Claude Code:

```sh
mkdir -p ~/.claude/skills
cp -r skills/pyxidize-primer ~/.claude/skills/
```

For other agents, follow their skills documentation; the folder follows the
Agent Skills format.
