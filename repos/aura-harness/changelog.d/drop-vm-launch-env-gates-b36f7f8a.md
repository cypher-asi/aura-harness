### The cloud launch smoke check runs on your own account

##### Changed

- `scripts/cloud-boot-smoke.sh` uses the Aura app's own sign-in by default, so you sign in in the app and run it with no credentials or account id. `AURA_SMOKE_ACCOUNT` is now an optional pin, and `AURA_SMOKE_HOME` with `--sign-in` is an option instead of a requirement.
- It runs on an account that already has machines. It lists them and leaves them alone, launches one new machine for a fresh throwaway member, and checks only that this machine is gone at the end.
- When a step after the launch fails, it destroys its own machine once and says whether that worked. It never retries and never touches another machine.
