### Assignment selectors stay optional across gateway providers

##### Fixed

- OpenAI and xAI Responses requests no longer make unused `assign` selectors mandatory. Gemini receives the assignment tool's JSON Schema without converting nullable enum entries to strings.
