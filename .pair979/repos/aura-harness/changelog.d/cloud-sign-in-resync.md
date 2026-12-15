### The coordinator fixes members stuck waiting for sign-in

##### Added

- A channel's coordinator can fix members held on a refused sign-in with `refresh_sign_in`. It checks each linked plan account with its provider (renewing a refused token), sets every cloud machine's plan secrets again, renews idle machines' routes 4 at a time, then lets the member waiting longest try before the others follow once one of its calls works. It names the accounts only your `/login` fixes, and runs at most once every 2 minutes.
- A cloud member held on its sign-in now reaches the coordinator, which can fix it, rather than only the channel. Within 10 minutes of a fix that found an account refused, the channel hears which account needs `/login`.

##### Changed

- Signing in again, or linking an account, while members wait for a sign-in runs the same fix, so the machines have the new token before anyone tries it.
- Held members are let go 3 at a time, 5 seconds apart, rather than all at once.
