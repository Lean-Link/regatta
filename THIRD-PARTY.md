# Third-party software

Regatta's own code is licensed MIT or Apache-2.0. It is built with libraries of others, each under its own
licence. `licenses/libraries.txt` names every one that is in the program, with its version, where its source is, and the
text of its licence. In the program these texts are under Help > About, and the setup file puts them in the folder of the
program. `node scripts/licenses.mjs` makes that file again after a library has changed.

Most ask only that their notice goes along. Six ask for more:

## mpp-reader 0.2.0

- Reads Microsoft Project's `.mpp` files. Used by `crates/mpp`, unmodified, as published at
  <https://crates.io/crates/mpp-reader>, where its source is too.
- Copyright © XB Software.
- Licensed under the GNU Lesser General Public License, version 3 or later (LGPL-3.0-or-later). The texts are
  `licenses/LGPL-3.0.txt` and that of the licence it adds to, `licenses/GPL-3.0.txt`.

What that means for whoever passes the program on, in short and not as legal advice: say that this library is in it and
under which licence, send the texts of both licences along, and make it possible to build the program again
with a changed version of the library. The last is met by the source of Regatta: change the line `mpp-reader` in
`crates/mpp/Cargo.toml` and build.

## cssparser 0.38.0, cssparser-macros 0.7.1, dtoa-short 0.3.5, option-ext 0.2.0 and selectors 0.41.0

- Parts of Tauri, which draws the window. Used unmodified.
- Licensed under the Mozilla Public License 2.0, whose text is in `licenses/libraries.txt`. It asks that their source can be
  had: it is at `https://crates.io/crates/` followed by the name.
