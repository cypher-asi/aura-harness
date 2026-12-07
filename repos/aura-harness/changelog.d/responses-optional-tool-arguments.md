### Optional tool arguments stay optional across ChatGPT calls

##### Fixed

- ChatGPT tool definitions now explicitly preserve optional fields across every tool. Implicit strict normalization had forced incompatible arguments into commands and assignments, and empty filters into status calls.
- Empty command-mode placeholders no longer make a direct command conflict with a shell script; genuinely conflicting commands are still refused.
- Repeated argument refusals warn after three matching errors and stop after four, even when arguments change. Assignment errors are also bounded per target; successful calls reset their own count.
