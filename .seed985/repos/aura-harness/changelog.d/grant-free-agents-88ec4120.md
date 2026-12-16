### Cloud fleet access errors

##### Changed

- When the fleet API returns `403`, the client reports that access was denied instead of suggesting agent enrollment. The client still prompts for a fresh sign-in when required and leaves retries to the user.
