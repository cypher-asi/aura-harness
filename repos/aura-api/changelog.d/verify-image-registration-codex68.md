### Verify cloud image registration

##### Fixed

- The publisher checks the returned build, commit and digest before reporting success. Authenticated publication failures identify the stage and a safe error category without exposing provider output.
