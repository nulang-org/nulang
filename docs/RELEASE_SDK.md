# Nulang release SDK

Each SDK archive contains the platform-qualified Nulang executable, the standard
library sources in `stdlib/`, and a `nulang-sdk/` directory with this guide,
license notices, and the durable job reference service. The bundled files
match the source revision used for the binary.

1. Download the archive for your platform and its matching `.sha256` file
   from [GitHub Releases](https://github.com/nulang-org/nulang/releases).
2. Verify the archive with `sha256sum -c <archive>.sha256` on Linux or
   `shasum -a 256 -c <archive>.sha256` on macOS. On Windows, compare the
   digest from `Get-FileHash <archive> -Algorithm SHA256` with its checksum file.
3. Extract the verified archive and rename the executable to `nulang`
   (`nulang.exe` on Windows). Keep the `stdlib/` directory next to the renamed
   executable. Add that directory to `PATH` to run the commands below. See the
   [installation guide](https://nulang.org/getting-started/installation/)
   for platform requirements.

## Build and run a package

```text
nulang --version
nulang nula new hello
cd hello
nulang fmt src/main.nula
nulang nula build
nulang .nula/dist/hello.nbc
```

For a package with a generated test, run `nulang nula new hello_lib --template
lib` and run `nulang nula test` inside it. Editors can start the bundled
language server with `nulang --lsp` or the debug adapter with `nulang --dap`.

## Test restart recovery

See [Durable jobs](durable_jobs/README.md). The automated check uses Python 3
and the release executable. The manual walkthrough uses only Nulang and a
terminal.

The release workflow exercises the packaged CLI on Linux x86_64 and arm64,
macOS Apple Silicon, and Windows x86_64. The archives are tested on hosted CI
images. System library availability can differ on other OS versions.
