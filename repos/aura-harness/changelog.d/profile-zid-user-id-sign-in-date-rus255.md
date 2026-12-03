### Profile shows the zID, user id and sign-in date

##### Added

- Profile's Overview and Settings' Account area show the signed-in zOS
  account's zID, user id and sign-in date (`YYYY-MM-DD HH:MM UTC`, as
  `/whoami` writes it), the same on the terminal and the desktop. A
  sign-in with no session behind it (a router token from the
  environment) shows each as "not available"; a guest sees none of them.
- `aura_auth::ZosAccount` (zID, user id and the session's `created_at`,
  never a token), `Identity::zos_account` and `AuthSummary::zos_account`.
- `aura_ui::events::ZosAccountView` and `UiCommand::SetModels::account`,
  which the session fills from the summary, so the account reaches every
  tab whenever the sign-in changes.

##### Changed

- The Account details row's hint reads "linked plans and usage", since
  the zID and user id are on the page now.
