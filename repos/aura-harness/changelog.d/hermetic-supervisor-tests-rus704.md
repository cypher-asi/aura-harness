### aura-app unit tests ignore an inherited supervisor

A test run started under a supervised app (such as the merge queue's checks) inherited `AURA_SUPERVISED`. As a result, channel summaries showed a supervisor member that the test never set up. In tests, the supervisor now reads as absent.
