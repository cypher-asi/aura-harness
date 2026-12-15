### The member card's live-update test no longer fails now and then

##### Fixed

- The `member_card_facts` test that checks resent session totals draw no
  frame sometimes failed in a full test run: it read the clock for each
  copy of the totals, so a millisecond between them made two different
  session starts, which the card rightly redraws for. The test now reads
  the session start once and sends the same totals twice, so it passes
  however long the run takes.
