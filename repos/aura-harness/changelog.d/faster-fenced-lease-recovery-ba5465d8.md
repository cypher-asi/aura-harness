### Faster merge queue recovery after desktop restarts

- A clean desktop shutdown releases its landing lease so the next session can claim and transfer to cloud without waiting. Upgraded queues can recover after a crash in four minutes from the last renewal instead of twelve, plus polling and Git time.
- On explicit operator request, coordinators can use `queue_release_lease` with the exact `force_revision` read from `queue_lease` to take over from another upgraded desktop. A changed lease, legacy writer or cloud runner is refused.
