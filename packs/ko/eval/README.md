# Korean pack evaluation set

The evaluation set for the Korean pack (`packs/ko`) is the repository's top-level [`eval/`](../../../eval/) folder: cards in [`eval/cards.md`](../../../eval/cards.md), a synthetic manifest example in [`eval/manifest.example.yaml`](../../../eval/manifest.example.yaml), and reports in [`eval/reports/`](../../../eval/reports/). The expected transcripts (`eval/manifest.yaml`) are the maintainer's own speech and are not in the repository ([D-83](../../../docs/adr/d-83-private-eval-manifest.md)), so others cannot rerun this set. It was not moved here, so that paths in earlier reports and decision records still work.

Korean pack revision 1 moved the phase 1 built-in rules without changing them. Instead of a new evaluation, tests check that the assembled cleanup prompt is byte-identical to phase 1.
