### Cloud agents need a zID sign-in

##### Changed

- Placing an agent or a member on a cloud machine, and starting the build
  provider, now need a zID sign-in (`aura login`); signed out, `/cloud`
  and a coordinator's `assign` say "Sign in with zID to use cloud
  agents". Machines already placed keep running, are taken back at a
  restart and come home with `/local` without one, and the merge queue
  runner keeps working. `AURA_CLOUD_REQUIRE_ZID=0` lifts the rule for
  development. `aura cloud status` shows the zID identity and the hub.
