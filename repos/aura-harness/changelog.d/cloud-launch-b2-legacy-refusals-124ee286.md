### Cloud VM refusals show the real cause

##### Changed

- When the Aura API refuses a cloud VM request with an explained launch failure, Aura now shows the API's message, such as "No free cloud VM slot. Every slot this account is granted is in use.", instead of "Cloud VM bootstrap refused (403). The service did not specify why." Retry rules stay the same, and text from any other response is still never shown.
