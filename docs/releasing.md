# Releasing Kale UI

Run **Bump Kale version** from the default branch in GitHub Actions and enter
the new version (for example, `0.3.1`). The workflow updates the workspace
manifest and both lockfiles, checks that all six crates can be packaged, and
opens a version bump PR. Follow the link in the run summary to review it.
Select **Approve workflows to run** on the PR to start CI, then merge it
once checks pass.

Merging the version bump PR into `master` starts **Publish Kale** for the
merge commit. The workflow checks the PR's version against Cargo before
publishing the packages.
Cargo and Gradle use the unprefixed workspace version (`0.3.1`).

You can also publish from a manually created `vX.Y.Z` tag, either by
pushing the tag or by selecting it when manually running **Publish Kale**.

The workflow runs CI, publishes the Rust libraries to crates.io, and publishes
`android-lib`, `standalone-host`, the Gradle plugin implementation, and both
plugin markers to Maven Central. It publishes `cargo-kale` after the Maven
Central publishing jobs complete. A separate job also publishes both plugin
IDs to the Gradle Plugin Portal, where they may need approval.

Configure the repository secret `CARGO_REGISTRY_TOKEN` with permission to
publish all six crates, including creating them on the first release.
The Android publishing steps use `MAVEN_CENTRAL_USERNAME`,
`MAVEN_CENTRAL_PASSWORD`, `SIGNING_KEY`, `GRADLE_PUBLISH_KEY`, and
`GRADLE_PUBLISH_SECRET`. Set `SIGNING_KEY_ID` and `SIGNING_PASSWORD` if the
signing key requires them.

If a registry needs more time to make a release available, wait for it to
appear and rerun failed jobs in the original workflow run. Completed jobs stay
published, and crate publishing skips versions already uploaded from the
same commit. If a Maven or Plugin Portal upload succeeded but its job
failed, check that registry's deployment status before retrying the
upload.
