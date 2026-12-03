/** The release the page offers. Keep in step with Cargo.toml and the GitHub release tag. */
export const VERSION = "0.1.0-alpha.5";

export const REPO = "https://github.com/wayjake/huckit";
/** The release's own page, with its notes. */
export const RELEASE_URL = `${REPO}/releases/tag/v${VERSION}`;
/** The disk image itself. scripts/make-dmg.sh names it Huckit-<version>-arm64.dmg. */
export const DMG_URL = `${REPO}/releases/download/v${VERSION}/Huckit-${VERSION}-arm64.dmg`;
