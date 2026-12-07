### Archive task sub-agents once their report is delivered

A `task` sub-agent, every attempt's instance, is archived once its final report reached its parent and nothing else waits on it, through the same checks as finished members; its parent and its permanent agent stay. On cloud machines the node now says which sub-agents are done (`SpawnsDone`, mesh protocol 3) and the app archives them only on that word, never because they stopped working. New work for a sub-agent calls its pending archive off.
