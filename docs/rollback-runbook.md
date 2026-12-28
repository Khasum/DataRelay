# Rollback runbook

Rollback is a stopped-process operation and is retained for every release.

1. Save the active configuration, logs, status output, and the release SHA.
2. Stop the service or process and wait for it to exit.
3. Confirm that every listener port can be rebound and no replacement is
   running.
4. Switch to the previous release tag or
   `phase/m3-mapobj-adapter@d973046` and build the workspace on the target.
5. Run `datarelay-engine --check-config <previous-config>` before starting the
   previous binary.
6. Start the previous service, verify its READY and STATUS output, and retain
   the failed release evidence for review.

Do not delete the previous tag or merge an open release PR during rollback.
The rollback procedure does not restore packets already dropped or sent.
