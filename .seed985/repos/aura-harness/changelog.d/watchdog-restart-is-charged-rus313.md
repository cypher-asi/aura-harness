### A machine watchdog restart counts against a merge's attempts

##### Changed

- When a runner machine's watchdog restarts the node because the merge queue's lease renewal has been stuck for 6 minutes, the merge it cuts off now uses up one of its three attempts, as other restarts for trouble do. Before, it went back for free, so a merge that kept hanging the lease could be retried forever. Stopping the node on purpose, restarting the runner and quitting the app still cost no attempt.
