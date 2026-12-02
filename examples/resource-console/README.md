# Resource console reference example

An intentionally small, static list-to-detail workflow using semantic HTML and ordinary URLs. All records are explicitly labeled fixtures; this example does not connect to Nulang Cloud or authorize any real action. No external UI dependencies or client-side routing are required.

Run `nulang nula build --web` or `nulang nula dev` in this directory. Run `python3 check.py /absolute/path/to/nulang` to build a disposable copy and verify the generated resource links, accessible table and property list, fixture labeling and local stylesheet. This is an example, not a new compiler or resource schema contract.

## Reusable components

The experimental `stdlib::web::resource` module provides typed, presentation-only shell, list/detail, table, property and event-timeline helpers. Callers supply trusted `Html` fragments constructed with escaping helpers and own all authorization, action dispatch and resource lookup. The shell follows the example's `/style.css` convention. Syntyr-compatible classes are inert without its styles.

Run `python3 check.py /absolute/path/to/nulang --syntyr` to build a disposable opt-in Syntyr variant. This uses the exact MIT assets already vendored in the Web preset, including its license; the plain build does not copy them. To enable it in an app, copy those three assets from `src/package/templates/syntyr/` into the app's static directory and import the two CSS files at the top of `style.css`.

For the optional browser regression, set `PLAYWRIGHT_PATH` to an installed Playwright module and `CHROMIUM_PATH` to its Chromium executable, then append `--browser` to the check command. The fixture application itself has no new dependency or client-runtime requirement.
