# PoC001 E6 | Reviewer return

Fill in the fields that apply. You may use a reviewer alias. Copy this file outside the extracted source before editing.

## Review identity and version

| Field | Reviewer entry |
| --- | --- |
| Run date and time zone | |
| Reviewer alias or preferred credit | |
| Review type | Frozen reproduction / new case / method or implementation |
| ZIP filename and observed SHA-256 | |
| How you checked the expected ZIP digest | |
| Package manifest SHA-256 | |
| OS, architecture, Python, rustc, Cargo, target and C toolchain | |
| Exact commands and exit codes | |
| Local modifications or redactions, if any | |

## Frozen reproduction

| Check | Actual result or first failure |
| --- | --- |
| Manifest verification | |
| Debug build and tests | |
| Release build and tests | |
| Authority AI, memory agent and policy controller scores | |
| Case IDs with differing reasons or effects | |
| Restart witness with local and forwarded refusal | |
| Timing observations or environment limitations | |

Attach `comparison.json`, `environment.json`, `report-debug.json`, `report-release.json` and the build/test logs generated under the runner output. Identify any missing files and the step at which execution stopped.

## New contribution or counterexample

| Field | Reviewer entry |
| --- | --- |
| Claim and scope you tested | |
| Closest prior work and citation, including the frozen baseline | |
| What you independently selected, changed, or contributed | |
| Who selected the case and who implemented or ran it | |
| Challenge input SHA-256 and prior commitment reference/date | |
| Expected reason, duty, effect count and contractual basis | |
| Observed reason and recorded effect for each approach | |
| Reproduction command, trace location and exit code | |
| Boundary, counterexample, equality or remaining uncertainty | |

Attach the exact challenge input and resulting JSON report when available. Include a minimal patch against the named base only if proposing a code change. If you revise a case after seeing its output, include both digests and explain the revision. For physical evidence, supply measurement provenance, units, timestamps, calibration and shared dependencies sufficient for interpretation.

## Credit and permission

Describe your contribution using your preferred role, such as case selection, validation, methodology or software. State the wording you would like to review before publication. List the specific material, if any, that you authorize the author to quote or redistribute and how you wish to be credited. Leaving this section blank grants no publication permission. Review access to parent-system materials is handled separately by the author.
