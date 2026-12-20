# Focused Rust feedback and seeded preship

## Decisions

Use focused tests during warm iteration, not as an automatic prelude to shipping. Keep all required preship and merged-target checks. Avoid manually running identical validation immediately before seeded preship.

## Cloud measurements

At `1adb55a96`, a disposable checkout used one Cargo job, cached registry sources, separate initially empty target directories and alternating warm run order. `aura-ios-stubs` is a leaf with one test: both paths returned the same test verdict, not equivalent gate coverage. These numbers do not estimate workspace-wide speedups.

From `repos/aura-harness`, the advisory command was `cargo test --locked -p aura-ios-stubs --lib tests::the_stubs_sign_in_the_user_and_list_their_desktop -- --exact`. The baseline was `bash .aura/queue-check.sh build && bash .aura/queue-check.sh test` from the root with `AURA_QUEUE_BASE` set to the seed. Passing times approximate verdicts using log creation through final output; failure times use the test verdict line. Totals exclude transport and merge queue time.

| Edit | Baseline | Focused | Feedback speedup | Focused then required validation |
| --- | ---: | ---: | ---: | ---: |
| Cold assertion addition | 434.12 s | 413.73 s | 1.05× | 451.56 s |
| Warm assertion and JSON field order edits (four paired runs, medians) | 24.13 s | 1.73 s | 13.95× | 25.75 s |
| Warm incorrect desktop field (one run) | 24.15 s | 1.72 s | 14.02× | Stopped on failure |

Both paths caught the same incorrect field assertion (exit 101). For passing edits, adding the advisory run increased total time by 4.0% cold and 6.7% warm.

## Duplicate work

Four immediate unchanged repeats of the seeded command took 21.42–21.74 s (median 21.52 s). This measures avoidable manual repetition, not evidence that every ship runs twice. Both phases ran formatting; standalone `cargo fmt --all -- --check` took 8.23 s median over three runs, included in duplicate costs rather than additive.

Next, evaluate sharing a successful formatting result only within one immutable validation run. Require identical trusted command, base, content, configuration, toolchain and environment; rerun if any input is uncertain or the earlier check did not pass. Never substitute advisory or seeded results for the merged-target gate.
