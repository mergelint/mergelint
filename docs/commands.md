# Commands

| Command | Does | State |
| --- | --- | --- |
| `mergelint rules` | lists the rules and presets the installed plugins define | built |
| `mergelint --version` | prints the version | built |
| `mergelint audit` | lints changes already merged | planned |
| `mergelint can-merge <change>` | judges one change; exit code says yes or no | planned |
| `mergelint why <change>` | explains each finding | planned |
| `mergelint init` | writes a first `mergelint.toml` | planned |
| `mergelint doctor` | checks the setup | planned |
| `mergelint check` | runs the declared checks that apply and records the result | planned |
| `mergelint next` | the one next action, for the role that asks; "wait" is an answer | planned |
| `mergelint status` | where every open change stands | planned |
| `mergelint start` / `submit` / `verdict` | the steps of one change, recorded | planned |
| `mergelint answer` | records a verifier's answer to a question a rule asks | planned |
| `mergelint approve` / `reject` | a person's decision, through a path only a person has | planned |
| `mergelint land` | merges a change that may merge, and writes its receipt | planned |
| `mergelint dashboard` | the same facts in a terminal UI | planned |

## Built

`mergelint rules` prints one line per rule, `<plugin>/<name>  <summary>`, with
`(asks an oracle)` after a rule that asks a question, then one line per preset.

Exit codes: `0` success, `1` failure, `2` usage.
