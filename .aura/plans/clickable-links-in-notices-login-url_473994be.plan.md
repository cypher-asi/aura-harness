---
name: Clickable links in notices (login URL)
overview: Make URLs in every chat notice, warning, error and system message real links, through one shared function that wraps plain text and marks bare URLs as links whose pieces span rows. Add a right-click on any chat link that copies its exact URL. Shipped from a fresh branch through the queue.
created_at: 2026-11-29T04:38:55Z
author: 6d00d1a1b2ac94f72d6344359aa941e8438c07275f6a08083424c82b71a03a31
model: claude/claude-opus-5-5
machine: aura-rus206-6d00
todos:
- id: shared
  content: 'linked_prefixed_lines in segments.rs: hard breaks, bare URLs muted, wrap_linked, hits; unit test'
  status: pending
- id: callers
  content: Notices, errors and system messages use it; their Laid carries links
  status: pending
- id: copy
  content: Right-click on a chat link copies its exact URL (copy_link_at)
  status: pending
- id: tests
  content: 'Tests: notice link, error link, 3+ row login URL hover/click exact, percent-encoding, copy; desktop hand+click'
  status: pending
- id: ship
  content: STYLEGUIDE line, changelog, fmt/clippy/size/tests, ship, report
  status: pending
---

# Clickable links in notices (login URL)

Make URLs in every chat notice, warning, error and system message real links, through one shared function that wraps plain text and marks bare URLs as links whose pieces span rows. Add a right-click on any chat link that copies its exact URL. Shipped from a fresh branch through the queue.

## Todos

- [ ] linked_prefixed_lines in segments.rs: hard breaks, bare URLs muted, wrap_linked, hits; unit test
- [ ] Notices, errors and system messages use it; their Laid carries links
- [ ] Right-click on a chat link copies its exact URL (copy_link_at)
- [ ] Tests: notice link, error link, 3+ row login URL hover/click exact, percent-encoding, copy; desktop hand+click
- [ ] STYLEGUIDE line, changelog, fmt/clippy/size/tests, ship, report

<!-- end of generated header: edit below -->

## Why the login URL is not a link

The `/login` text comes from `aura-app/src/event_loop/auth.rs` (`await_browser`, `await_pasted_code`) as a system message holding a `\n` and then the URL. In `aura-ui-terminal`, a system message never reaches link detection:

- A one-line notice (`is_notice`) and an error (`error_lines`, the `✗` lines of `ShowError`) are drawn by `renderer/segments.rs::prefixed_lines`, which wraps plain text with no links.
- A multi-line system message, which is what `/login` sends, goes through `content_lines` → `render_text_segment`. That function runs markdown and links only for the agent's and the user's roles; for `MessageRole::System` it falls back to the same `prefixed_lines`.

So the cause is the first suspect: notices skip link detection. The URL matcher itself is fine. `markdown/urls.rs::bare_url` and `is_url_char` accept `%`, `&`, `=` and `+`, so a percent-encoded query stays whole. The markdown wrapper (`wrap_linked`) already splits a long word across rows and gives every piece the same link number. The chat then underlines all pieces of the hovered link (`chat_panel/links.rs::underline_hovered`), and a click on any piece opens the one URL. Notices just never got there.

## One shared fix

- **New in `renderer/segments.rs`:** `linked_prefixed_lines((prefix, prefix_color), text, text_color, width, theme) -> (Vec<Line>, Vec<LinkHit>)`.
  - It splits the text at hard line breaks and finds the bare URLs on each line with `bare_url`.
  - URLs are styled `muted` with no underline (the `link_style` rule of #55/#89), and the rest of the line keeps the message's colour.
  - It wraps each line with `wrap_linked`: the prompt on the first row, the indent on the rest, as `prefixed_lines` does.
  - It returns the hits with chat line numbers and one link number per URL.
  - Each hit passes the existing `is_openable_url` check. Links that don't qualify (non-web schemes) stay plain text, as markdown links do.
  - Making `bare_url` and `wrap_linked`/`Linked` reachable is a visibility change only (`pub(in crate::renderer)`).
- **Callers:** `prefixed_lines` stays for its other caller, the diff header.
  - `message_lines`' notice branch and `error_lines` switch to the linked version, so warnings, successes, errors and one-line notices get links.
  - `render_text_segment`'s system branch switches too, which covers multi-line system messages such as `/login`'s.
  - The `Laid` each returns carries the links (`Laid { links, .. }`), the same path replies use. Hover, click, cover and desktop-hand all work as for chat links.
- **Out of scope:** the transient status-bar notification (`notifications.current`) is one cut-short line with no hit map. It stays as is, and the report says so.

## Copying the exact URL

- **Right-click copies:** a right-click on any chat link, in a notice or a reply, copies its full URL. In `app/mouse.rs::right_click`, before the menus: `self.copy_link_at(column, row)`, a new function in `app/chat_links.rs`. It sets `select.copy_pending_text` to the hit's `url` and the label to "the link", the path the code block ⧉ Copy button already uses. It shows "Copied the link (N characters)". The copied URL comes from the hit's `Arc<str>`, not the screen, so it has no line breaks or wrap indents.
- **Agent links:** an agent-code link (`aura-agent:`) gets no copy; right-click falls through as today.

## Shown in full, not shortened

I'm keeping the URL shown in full, not shortened to `claude.ai/oauth/authorize…`:

- The notice tells the user to use the URL on another machine (`/login … paste`). A full URL can be read, checked and selected there.
- A shortened label would make a plain text selection copy the label rather than the URL.
- The full URL is what the browser was sent to. With right-click copy giving the exact URL in one piece, the length costs only a few muted rows.

## Tests

The renderer tests go in `renderer/tests/notice_links.rs`, with a `mod` line in `renderer/tests/mod.rs`. The others sit next to what they test.

- **A URL in a notice is a link:** a `ShowWarning("see https://example.com/docs.")` row becomes a link to `https://example.com/docs`, without the full stop. The link text is `muted` and not underlined at rest, and the rest of the line keeps the warning's colour.
- **An error's URL:** a `ShowError` URL is a link too.
- **The login notice, wrapped:**
  - It uses the real shape of the text: `Opened in your browser to sign in to Claude:\n<url>\nWaiting…`, with a ~300-character `https://claude.ai/oauth/authorize?code=true&client_id=…&redirect_uri=https%3A%2F%2Fconsole.anthropic.com%2Foauth%2Fcode%2Fcallback&scope=org%3Acreate_api_key+user%3Aprofile&code_challenge=…&state=…`.
  - In a narrow chat it spans 3 or more rows.
  - Hovering any of those rows underlines the cells of every row, and only the URL's cells.
  - A click on the last row opens exactly the full URL, compared byte for byte, percent escapes, `+` and `&` included (`opened_links`).
- **Copy:** a right-click on the URL's middle row puts the exact URL in `take_copy_text`, with no `\n` and no spaces. A right-click on plain notice text copies nothing and falls through to its old behaviour.
- **Unit test (`segments.rs`):** `linked_prefixed_lines` keeps hard line breaks and the prompt on the first row, and numbers two URLs on one line as two links.
- **aura-desktop (`shell/pointer/tests`):** a notice URL shows the hand cursor, through `hovers_link`, and a click opens it. This checks that the desktop path is the shared one.

## Shipping

- Run fmt, clippy on the touched files, the file-size check, and tests for aura-ui-terminal and aura-desktop.
- Add a STYLEGUIDE line under links: notices', warnings' and errors' URLs are links, and a right-click on a link copies it.
- Add the fragment `changelog.d/notice-links-rus206.md`.
- Work on a fresh branch from `origin/main`. Use `git_ship` if the tool is offered; otherwise commit only my paths, push with `git_push` to the one branch this machine pushes, and open the PR with `gh`. Report the PR and the merge commit.
