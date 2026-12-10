### The UI protocol can cross a network

##### Changed

- Every `UiCommand` and `UiEvent`, and every type they carry, is now
  serde, so a desktop can drive a hub on another machine
  (`docs/aura-in-the-cloud.md` P5). Three variants stay local and refuse
  to serialize: a chat's live shell (`UiCommand::Terminal`), a vault
  value on its way to the clipboard (`UiCommand::CopySecret`) and a
  typed password (`UiEvent::LoginCredentials`).
