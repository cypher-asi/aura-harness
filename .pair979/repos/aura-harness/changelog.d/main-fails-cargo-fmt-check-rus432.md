### The formatting check passes on main again

##### Fixed

- `cargo fmt --all -- --check` failed on main because one module declaration in the terminal UI's app module was out of order. It is back in rustfmt's order, so CI's formatting check passes again.
