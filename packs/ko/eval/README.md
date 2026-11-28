# Korean pack evaluation set

The evaluation set for the Korean pack (`packs/ko`) is the repository's top-level [`eval/`](../../../eval/) folder: cards in [`eval/cards.md`](../../../eval/cards.md), expected transcripts in [`eval/manifest.yaml`](../../../eval/manifest.yaml), and reports in [`eval/reports/`](../../../eval/reports/). It was not moved here, so that paths in earlier reports and decision records still work.

Korean pack revision 1 moved the phase 1 built-in rules without changing them. Instead of a new evaluation, tests check that the assembled cleanup prompt is byte-identical to phase 1.
