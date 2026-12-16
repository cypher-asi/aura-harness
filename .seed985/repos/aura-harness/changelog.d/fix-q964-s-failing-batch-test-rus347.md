### A lone entry's checks no longer think they test a batch

##### Fixed

- The merge queue's checks get `AURA_QUEUE_BATCH` and `AURA_QUEUE_BASE`
  only from the queue, never from the process the queue runs in. Before,
  a queue started with either variable set (the queue's own tests, run
  as a batch's check) passed it to every check: a lone entry's checks
  ran every test instead of failing fast, onto a stale base, and the
  test `a_batchs_checks_run_every_test_and_an_entry_alones_fail_fast`
  failed in every batch.
