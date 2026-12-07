### Coordinators recover from invalid assignments without looping

##### Fixed

- ChatGPT tool calls preserve optional arguments, so follow-ups to existing members can omit `placement` instead of repeatedly failing validation.
- Repeated assignment failures warn the coordinator after three attempts and stop the turn after four with the recipient, reason, and corrective guidance visible in chat. Rewording the brief does not reset the counter; a successful assignment does.
