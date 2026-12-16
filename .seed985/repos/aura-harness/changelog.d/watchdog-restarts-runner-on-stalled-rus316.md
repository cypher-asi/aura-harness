### The merge queue runner restarts itself when its lease renewal stalls

##### Fixed

- A cloud merge queue runner that is still running but has stopped
  renewing its landing lease (the 50-minute hangs on q824 and q844) is
  now restarted by its own machine. Once a renewal has waited 6 minutes,
  the node stops the runner, keeping its settings and its lease, and
  exits. systemd starts it again and the queue carries on, before the
  lease runs out and without anyone pressing Stop. While renewals are
  healthy the node pings systemd's watchdog, so a node that freezes
  completely is restarted within 2 minutes too.
