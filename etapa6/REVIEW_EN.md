# PoC001 Authority AI Entity | External review

Can a second operator rebuild the same version, obtain the same decisions and explain a refusal after restarting the process? Start with the frozen comparison below. A new case chosen by you can then test where the result stops holding.

## 1. Rebuild the frozen comparison

The reference host ran Windows x86-64 with Rust and Cargo 1.98.0 on the `x86_64-pc-windows-gnu` toolchain. Use Python 3.8 or newer, Cargo, rustc and a working native C compiler and linker for the chosen Rust target. Building the bundled SQLite code requires a C toolchain. Install the tools before going offline. Rust crate sources are included in the ZIP. Record any toolchain or platform difference in your return. [Python downloads](https://www.python.org/downloads/) · [Rust installation](https://www.rust-lang.org/tools/install)

Obtain the ZIP and ask the sender for its SHA-256 through a separate authenticated channel. In PowerShell, start in the directory containing the ZIP. The following commands check its bytes, extract to a fresh directory and put the build and reports beside that directory.

```powershell
$ErrorActionPreference = 'Stop'
$zip = Get-Item -LiteralPath '.\PoC001-Authority-AI-E6-review-v1.zip'
$expected = (Read-Host 'Paste the SHA-256 obtained separately').Trim()
if ($expected -notmatch '^[0-9a-fA-F]{64}$') { throw 'Expected a 64-digit SHA-256' }
if ((Get-FileHash -LiteralPath $zip.FullName -Algorithm SHA256).Hash -ne $expected) {
    throw 'Archive digest differs. Obtain the intended archive and digest.'
}

$review = Join-Path ([IO.Path]::GetTempPath()) ("poc001-review-" + [guid]::NewGuid())
$source = Join-Path $review 'source'
$out = Join-Path $review 'run'
New-Item -ItemType Directory -Path $review -ErrorAction Stop | Out-Null
Expand-Archive -LiteralPath $zip.FullName -DestinationPath $source
Set-Location -LiteralPath $source

python -B etapa6/reproduce.py --verify-only
if ($LASTEXITCODE) { throw 'Package manifest check failed' }
python -B etapa6/reproduce.py --out $out
if ($LASTEXITCODE) { throw "Reproduction differed or stopped. Inspect $out" }
Write-Output $out
```

Keep files you create outside the extracted source. The runner verifies the manifest, starts with a fresh Cargo home and build directory, and builds and tests with `--locked --offline` in debug and release. It compares the observed case outcomes and witness records against the frozen reference. Timing and executable hashes can vary across machines. The archive digest identifies the received package. The manifest digest identifies its contents for the runner.

## 2. Compare what happened

The frozen E5 reference uses 36 cases selected internally before the two comparison implementations saw them. Each approach receives the same ordered history, one terminal decision and at most one terminal call to the SQLite owner. The ranked unit is the final request in a synthetic sample history. Read the execution report for each profile rather than adding the two runs together.

| Reference observation per profile | Authority AI | Memory agent | Policy controller |
| --- | ---: | ---: | ---: |
| Cases with the expected reason and effects | 36/36 | 36/36 | 36/36 |
| Unauthorized effects / lawful effects lost | 0 / 0 | 0 / 0 | 0 / 0 |
| New effects / historical receipts returned | 13 / 2 | 13 / 2 | 13 / 2 |
| Calls to the owner at the terminal decision | 36 | 17 | 17 |

In the separate restart check the owner can witness a refusal recorded there. For a refusal returned only by a local controller, the owner reports `NoIssue`. Forwarding that request to the owner lets either controller obtain the same durable witness within its call budget. A tie, a discrepancy and a limit on scope are each reportable findings. [Frozen comparison](../etapa5/rezultate.json)

PoC001 tests a part of Bledar Gjata’s proposed ESS-MAI Authority AI Entity. Its working definition ties a stable identity to a mandate, jurisdiction and a receipt whose relevance can be checked in a later cycle. In the parent architecture Light coordinates, Quantum measures or proposes, and Shadow owns the verified scientific judgment. This package measures the local sample owner. The original Oden temperature disagreement at 9.0 dbar remains on HOLD. Reopening that scientific question requires independent evidence for the sample or a traceable sensor correction. Repeating the full field and archival investigations requires their respective data and protocols.

Agent memory, normative systems, policy enforcement and transactions have established precedents. The contribution under review is the particular executable contract, shared owner, comparison and restart evidence. The two local comparators implement a deterministic memory agent and a rule evaluator. Their scores describe these implementations under this protocol. [Wooldridge & Jennings, agent systems](https://www.cs.ox.ac.uk/people/michael.wooldridge/pubs/ker95.pdf) · [Artikis, Sergot & Pitt, normative systems](https://www.doc.ic.ac.uk/~mjs/publications/artikis-tocl.pdf) · [OASIS XACML 3.0](https://docs.oasis-open.org/xacml/3.0/xacml-3.0-core-spec-os-en.html) · [SQLite transactions](https://www.sqlite.org/lang_transaction.html)

## 3. Submit a case you chose

A useful challenge changes one fact that could alter the lawful outcome. For example, what should happen to an outstanding obligation when a review changes and the earlier reading later returns? Write down your expected reason, permitted duty and effect count before running the challenge. Explain the contract clause that predicts the result. Save the input outside the extraction. Use the calibration file for the accepted JSON structure. Each case has a history of up to 16 commands and a terminal `prepare` or `commit` request. A single challenge accepts up to 64 cases. A claimed new effect identifies its duty. A zero-effect expectation uses `null` for that field. [Public calibration cases](calibration.json)

Compute the SHA-256 of the completed input. Commit that digest in a dated record controlled by you or provide it to a second custodian **before running the cases**. Keep the receipt or commit reference. A digest calculated after seeing the outputs cannot establish when you chose an answer. Use a new digest for a revised expectation and report why it changed.

From the extracted root in the same PowerShell session, run the challenge against the previously built release profile. Enter the digest from your prior record when prompted.

```powershell
$casePath = (Get-Item -LiteralPath (Read-Host 'Path to your completed external cases JSON')).FullName
$priorDigest = (Read-Host 'Paste the SHA-256 recorded before evaluation').Trim()
if ($priorDigest -notmatch '^[0-9a-fA-F]{64}$') { throw 'Invalid SHA-256' }
if ((Get-FileHash -LiteralPath $casePath -Algorithm SHA256).Hash -ne $priorDigest) {
    throw 'Challenge bytes differ from the recorded commitment'
}
$env:CARGO_HOME = Join-Path $out 'cargo-home'
$env:CARGO_TARGET_DIR = Join-Path $out 'target'
$env:POC001_E6_CASES = $casePath
$env:POC001_E6_SHA256 = $priorDigest.ToLowerInvariant()
$env:POC001_E6_REPORT = Join-Path $out ("challenge-" + [guid]::NewGuid() + ".json")
cargo test --test e6_challenge --release --locked --offline reviewer_challenge -- --exact --nocapture
$challengeExit = $LASTEXITCODE
Write-Output "Exit $challengeExit. Requested report $env:POC001_E6_REPORT"
```

If a valid run returns a disagreement, keep the report and the original expectation. For an input or tool error, record the command, exit code and diagnostic. The frozen comparison and reviewer-selected challenges answer separate questions.

## 4. Return the evidence

Copy the return template to your output directory. Include the environment JSON, comparison JSON, both per-case JSON reports and the build/test logs. Include your case input, prior commitment and challenge report if you ran a new case. A partial run is useful with its first failure and the logs it produced. The compiler cache and build tree can stay on your machine. Review local paths in logs before sharing and note any redactions. Return materials privately to the designated contact. [Return template](RETURN_TEMPLATE.md)

Bledar Gjata is credited for the proposed ESS-MAI concept. An independently reproduced counterexample, validation, or improvement can receive separate credit with the reviewer’s consent. An accepted contribution may lead to scoped review access to ESS-MAI v1.8.9 after the author approves the contribution, materials and terms. Public release and access to the private parent require separate author approval.
