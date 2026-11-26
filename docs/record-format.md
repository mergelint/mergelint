# Record format

A record is one line of text that says something happened to a change at a
specific commit. Records are the only evidence rules accept.

The format is fixed here. The parser is not built yet.

## Where records live

- While a change is open: the first line of a comment on its pull request.
- After it merges: trailers on the commit that lands on `main`.

Nothing else stores them. Where a change stands is computed from its records
each time it is asked.

## Lines

```text
mergelint-checks sha=<sha> result=pass evidence=<path>
mergelint-verify-start sha=<sha> verifier=<name> agent=<name>
mergelint-verdict sha=<sha> verdict=<verdict> evidence=<path or url>
```

- The first word is `<prefix>-<kind>`. The prefix is `mergelint` unless the
  repository configures another.
- The rest is `key=value` pairs separated by single spaces. A value has no
  spaces.
- `sha` is the full commit hash, 40 or 64 lowercase hex digits. An abbreviated
  hash is not a record.
- The author of the comment is the actor of the record.

## Verdicts

| Value | Meaning | Passes |
| --- | --- | --- |
| `PASS` | verified, nothing to add | yes |
| `PASS+NOTES` | verified, with notes that do not block | yes |
| `FAIL` | verified, and it does not hold | no |
| `cannot-run` | the verifier could not run what it needed | no |
| `not-run` | the verifier did not try | no |

Only `PASS` and `PASS+NOTES` pass. A verdict that could not run is never a pass.

## Covering the head

A record covers the head when its `sha` is the head.
