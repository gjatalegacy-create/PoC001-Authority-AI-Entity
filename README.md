# PoC001 · Authority AI Entity

**Can a later process explain why a requested action stopped?** PoC001 tests Bledar Gjata's proposed Authority AI Entity paradigm in ESS-MAI. An authority has a defined role, a mandate, a jurisdiction and an identifiable owner of each effect. This release lets another reviewer rebuild the experiment, check the decision against the owner's ledger, and challenge it with new cases.

**Release v1.0.0 · E6 review candidate v1 · 11 December 2026.** [Review package](https://github.com/gjatalegacy-create/PoC001-Authority-AI-Entity/releases/download/v1.0.0/PoC001-Authority-AI-E6-review-v1.zip) · [Technical report](https://gjatalegacy-create.github.io/PoC001-Authority-AI-Entity/) · [Hugging Face data and mirror](https://huggingface.co/datasets/gjata-legacy/poc001-authority-ai-entity)

## Demonstrated contribution

The executable contribution is a bounded Rust contract, two independently implemented local comparison controllers, a preselected test corpus and an offline reproduction package. A common SQLite owner records which duty produced an effect. The evaluation checks the returned reason as well as the durable write. A separate restart control asks whether the owner can witness the refusal after its original process has exited.

| Frozen E5 comparison, Windows | Authority AI | Memory agent | Policy controller |
| --- | ---: | ---: | ---: |
| Cases with the expected reason and effects | 36/36 | 36/36 | 36/36 |
| Unauthorized effects / lawful effects lost | 0 / 0 | 0 / 0 | 0 / 0 |
| Terminal calls to the owner | 36 | 17 | 17 |
| Cases that updated the owner's last recorded issue | 17 | 0 | 0 |

Each approach recorded 13 lawful new effects. When the local comparators forwarded a refused request to the owner, both recovered the same durable reason after restart within the same one-call budget. This ties the observed difference to where the decision was recorded. The experiment yielded a tie on terminal correctness. [Frozen results](https://github.com/gjatalegacy-create/PoC001-Authority-AI-Entity/blob/main/etapa5/rezultate.json)

## Proposed innovation and limits

The hypothesis is that binding role, mandate, evidence, reason and owned effect across cycles can make self-governance auditable when authority changes or work resumes. Agent memory, rule evaluation, provenance and database transactions have established precedents. This release measures their specific composition on one synthetic sample, with trusted ordered inputs. Scientific verification remains with Shadow in the parent architecture. The Oden temperature disagreement at 9.0 dbar remains on HOLD. External case selection, independent reproduction and any claim of broader comparative advantage remain open.

## Reproduce and challenge

Check the archive SHA-256, extract the ZIP to a new directory and run the following from its root with an installed Rust toolchain, native C compiler/linker and Python. Cargo uses the 50 dependency packages included in the archive. The full English guide covers prerequisites, file verification, custom cases and the return format. [Reviewer guide](https://github.com/gjatalegacy-create/PoC001-Authority-AI-Entity/blob/main/etapa6/REVIEW_EN.md)

```powershell
python -B etapa6/reproduce.py --verify-only
if ($LASTEXITCODE) { throw 'Package integrity check failed' }
$out = Join-Path $env:TEMP ("poc001-e6-" + [guid]::NewGuid())
python -B etapa6/reproduce.py --out $out
if ($LASTEXITCODE) { throw 'See comparison.json and Cargo logs' }
```

Archive SHA-256 is `09d9a2610e56237ae7e5f316c039542c367329ab249191f219152c03f9c685d1`. The author-side clean Windows rebuild passed the 91 historical tests and three E6 test invocations per profile, debug and release. The three include two repeated comparison controls. The 36 cases and six restart observations reproduced with zero substantive differences. A calibration with a deliberately incorrect reason reported three discrepancies across the three approaches while the durable effect count remained zero.

## Authorship, prior work and citation

**Bledar Gjata (Gjata Legacy)** proposed the ESS-MAI Authority AI Entity. Cite this release as *PoC001 Authority AI Entity: Mandated Effects and Durable Reasons After Restart*, v1.0.0 (2026). Cite the [versioned software record on Zenodo](https://doi.org/10.5281/zenodo.25077288) using **10.5281/zenodo.25077288**. [Author ORCID](https://orcid.org/0009-0003-7854-266X) · [Versioned release](https://github.com/gjatalegacy-create/PoC001-Authority-AI-Entity/releases/tag/v1.0.0)

- Historical PoC002 provided the earlier executable authority hierarchy and associated technical report. [PoC002 software DOI](https://doi.org/10.5281/zenodo.23813496) · [PoC002 report DOI](https://doi.org/10.5281/zenodo.23813625)
- The Oden CTD observations are credited to Noémie Planat, Vincent Doriot, Lina M. Rotermund, Julia C. Muchowski and the Swedish Polar Research Secretariat. [Original data](https://doi.org/10.5281/zenodo.17530624)
- Prior work includes Wooldridge and Jennings on intelligent agents, Artikis, Sergot and Pitt on norm-governed computation, and OASIS XACML on policy decisions and enforcement. [Agent systems](https://www.cs.ox.ac.uk/people/michael.wooldridge/pubs/ker95.pdf) · [Norm-governed systems](https://www.doc.ic.ac.uk/~mjs/publications/artikis-tocl.pdf) · [XACML 3.0](https://docs.oasis-open.org/xacml/3.0/xacml-3.0-core-spec-os-en.html)

New code is licensed under Apache-2.0. New documentation, including the accompanying report, is licensed under CC BY 4.0. Upstream source, data and bundled dependencies retain their respective notices. [License scope](https://github.com/gjatalegacy-create/PoC001-Authority-AI-Entity/blob/main/LICENSING.md)

Reviewers can contribute a reproduction, a counterexample or a bounded extension. Record the expected result before running any new case. Include the original contribution, closest prior work and the name or alias you consent to have credited. The author reviews attribution and any separate access to ESS-MAI v1.8.9. [Reviewer return template](https://github.com/gjatalegacy-create/PoC001-Authority-AI-Entity/blob/main/etapa6/RETURN_TEMPLATE.md)
