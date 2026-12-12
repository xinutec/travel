{-
travel/gate.dhall — this repository's commit gate.

Started as a copy of fleetwatch's table, since travel was made from fleetwatch's
skeleton; fleetwatch's own rows (its Android poller, the board package and the
golden wire fixture they read) went with the code they checked.

The generated `gate.json` is committed; `the table matches its Dhall` re-renders
and diffs it, so running the gate needs no `dhall`.
-}
let G = ../dev-lint/gate/schema.dhall

in  { name = "travel"
    , checks =
          [ G.Check::{
            , name = "formatting"
            , argv = G.inDevShell [ "cargo", "fmt", "--all", "--check" ]
            , timeout_s = 180
            }
          , G.Check::{
            , {-  Clippy gets its own target directory: clippy-driver and rustc
                  fingerprint the workspace differently and evict each other in a
                  shared one, forcing a full recompile. A dedicated directory keeps
                  both caches warm.

                  The script read this from `$CARGO_CLIPPY_TARGET_DIR` with the path
                  below as the default. A table's `env` is data, not shell, so there is
                  no expansion — and the override had no other caller, so the default
                  is simply the value now.
              -}
              name = "clippy"
            , argv =
                G.inDevShell
                  [ "cargo", "clippy", "--all-targets", "--", "-D", "warnings" ]
            , env = G.clippyTarget
            , timeout_s = 1800
            }
          , G.cargoDoc
          , G.Check::{
            , {-  The whole suite, `tests/*_db.rs` included, against a throwaway
                  MariaDB on a free port. Without it the DB tests FAIL rather than
                  skip (tests/common), as they are the only check on the SQL.

                  No `--grant-all`: this suite uses the one database it is given.
              -}
              name = "tests (against a real MariaDB)"
            , argv =
                G.withTestDb
                  "../"
                  [ "--database"
                  , "travel"
                  , "--user"
                  , "travel"
                  , "--password"
                  , "travel"
                  , "--url-env"
                  , "TRAVEL_TEST_DATABASE_URL"
                  , "--"
                  , "cargo"
                  , "test"
                  ]
            , timeout_s = 1800
            }
          , G.Check::{
            , {-  Generated-types drift: regenerate the ts-rs bindings into a scratch
                  directory and fail if the committed frontend output differs. Catches
                  a Rust API-type edit that was not regenerated and committed.
              -}
              name = "generated types are current"
            , argv = G.inDevShell [ "scripts/gen-types.sh", "--check" ]
            , timeout_s = 900
            }
          , G.Check::{
            , {-  `--frozen-lockfile` is pnpm ci: install exactly pnpm-lock.yaml, or
                  fail. The gate has to run from a clean checkout — a fresh clone, or
                  CI — not just a warm dev machine.
              -}
              name = "frontend deps match the lockfile"
            , cwd = "frontend"
            , argv = G.inDevShell [ "pnpm", "install", "--frozen-lockfile" ]
            , env = G.nonInteractive
            , timeout_s = 900
            }
          , G.Check::{
            , name = "frontend lint"
            , cwd = "frontend"
            , argv = G.inDevShell [ "pnpm", "run", "lint" ]
            , env = G.nonInteractive
            , timeout_s = 900
            }
          , G.Check::{
            , name = "frontend typecheck (e2e)"
            , cwd = "frontend"
            , argv = G.inDevShell [ "pnpm", "run", "typecheck:e2e" ]
            , env = G.nonInteractive
            , timeout_s = 900
            }
          , G.Check::{
            , {-  `../../dev-lint`, not `../dev-lint`: cwd is `travel/frontend`.
              -}
              name = "frontend build"
            , cwd = "frontend"
            , argv =
                G.ngBuild
                  "../../"
                  [ "dist/travel-web/browser" ]
                  [ "pnpm", "exec", "ng", "build" ]
            , env = G.nonInteractive
            , timeout_s = 1800
            }
          , G.Check::{
            , name = "frontend unit tests"
            , cwd = "frontend"
            , argv = G.inDevShell [ "pnpm", "test" ]
            , report = Some G.Report.Ng
            , env = G.nonInteractive # G.oneAngularWorker
            , timeout_s = 1800
            }
          , G.Check::{
            , {-  The L2 phone-width layout harness: `e2e/serve.mjs` serves the dist the
                  build row wrote and the specs assert no overlap or overflow at Pixel
                  width.
              -}
              name = "frontend ui-check (phone-width layout harness)"
            , cwd = "frontend"
            , argv = G.inDevShell [ "pnpm", "run", "ui-check" ]
            , {-  Playwright DELETES this at the start of every run, so the run made
                  to investigate a failure is the run that erases it — and no option
                  turns that off (`preserveOutput` is about PASSING tests). Declaring
                  it here makes the gate copy it aside when this check fails. #1545
              -}
              artifacts =
              [ "test-results" ]
            , env = G.nonInteractive
            , timeout_s = 1800
            }
          , G.checkTable "../dev-lint"
          , G.devLint "../"
          , G.Check::{
            , {-  dev-lint's PII rule refuses a booking reference only if it is on the
                  denylist, which deploy/hm-agents.nix refreshes daily from travel's own
                  data. A job that has stopped would let the next booking through in
                  silence; this says so at the next commit.
              -}
              name = "the booking denylist is fresh"
            , argv = [ "python3", "-I", "scripts/sync-denylist.py", "--check" ]
            , timeout_s = 60
            }
          ]
        # G.acting "../dev-lint"
    }
