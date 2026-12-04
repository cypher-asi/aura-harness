### The merge queue's git never waits on a password prompt program

##### Fixed

- The queue's git turned off git's terminal prompt but still ran any
  askpass program it found (`GIT_ASKPASS`, `core.askPass`,
  `SSH_ASKPASS`). With no `gh` token, a push could wait on one nobody
  answered until git's 5-minute timeout, and the queue never held with
  "run `gh auth login`". An askpass program that did answer sent a login
  the queue never chose. The queue's git now runs no prompt program, so
  a missing login fails at once and holds the queue saying so. This was
  also why `push_auth::without_a_token_git_cant_sign_in_and_the_queue_holds_saying_so`
  failed on the queue runner (q853 hung, q851 was refused). The test
  now also clears credential helpers the machine's own git config names.
