# icons

The icons and pictures that the app shows. `assets/icons/` holds one `.svg` for each icon, and `Icon` in `src/lib.rs` names them.

To add an icon, put its `.svg` in `assets/icons/` and add a line to `icons!`. The build fails when the file is missing.
