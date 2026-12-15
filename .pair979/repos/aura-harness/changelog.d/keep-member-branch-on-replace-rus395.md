### Cloud members keep their branch when their machine is started again

##### Fixed

- A cloud channel member placed on a fresh machine mid-task (its
  machine replaced, or its start retried or begun again after a
  restart) keeps its branch: the machine checks the branch out where
  `origin` has it and merges main on top. Before, the branch was made
  afresh at main's tip, so the member's checkout lost every commit it
  had pushed (they were still on `origin`).
