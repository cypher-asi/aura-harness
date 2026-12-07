### Silent model streams are retried inside the model call

##### Fixed

- A model stream that goes silent for 90 s before any tool call ran is
  sent again within seconds, inside the same model call and at one step
  lower thinking effort, instead of failing the whole turn and waiting a
  minute or more for a "carry on" turn. At most two such retries per
  call; silence after a tool call ran still ends the turn, so no tool
  runs twice.
- While the model writes a tool's input the stream may stay quiet for
  up to 4 minutes, since the API holds back each input value until it
  is complete. The timeout box in the node log names the tool whose
  input was open.
