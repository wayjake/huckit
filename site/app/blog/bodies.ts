// Each post's text, by slug. Kept apart from posts.ts, which the build config
// reads and so must stay free of components.
import EncryptionAfterAi from "~/blog/encryption-after-ai";

export const BODIES: Record<string, () => React.ReactNode> = {
  "encryption-after-ai": EncryptionAfterAi,
};
