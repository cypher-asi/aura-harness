### Start enrolled cloud members on fresh agent machines

##### Fixed

- Managed placement now requests an empty private machine instead of an unsupported snapshot or fork. After readiness it transfers committed history to the authenticated node and checks the exact commit before moving the agent record.
