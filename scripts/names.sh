# Sourced by the other scripts, in the repository's folder: the app's $version and names. A pre-release,
# with a hyphen in its version, is an app of its own beside the normal one, as in
# crates/dv-platform/src/names.rs. scripts/install.sh is run without the repository, and has them itself.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case $version in
  *-*)
    title="Diff Viewer Alpha"
    name=diff-viewer-alpha
    command=dv-alpha
    bundle_id=app.diff-viewer.alpha
    icon=crates/dv-app/assets/AppIcon-alpha.png
    ;;
  *)
    title="Diff Viewer"
    name=diff-viewer
    command=dv
    bundle_id=app.diff-viewer
    icon=crates/dv-app/assets/AppIcon.png
    ;;
esac
