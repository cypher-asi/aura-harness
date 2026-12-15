### Reject queue reads across authority changes

##### Added

- Pin disposable reads to the registered endpoint through validation, bound the read time and invalidate grants on every authority transition. Production remains disabled.
