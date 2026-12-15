// "Encryption after AI": what was announced in December 2026, what it does and
// doesn't touch, how public-key cryptography is being upgraded, how to tell
// whether an app needs it, and how Huckit's session sync is designed around
// it. Every claim about the news and the standards is linked to where it was
// said; keep it that way.

const SRC = {
  statement: "https://www.whitehouse.gov/wp-content/uploads/2026/12/Encryption-Statement.pdf",
  aup: "https://www.anthropic.com/aup",
  thn: "https://thehackernews.com/2026/12/anthropic-bans-use-of-claude-ai-to.html",
  techcrunch:
    "https://techcrunch.com/2026/12/08/anthropic-bans-use-of-claude-to-research-vulnerabilities-in-widely-used-encryption/",
  cnbc: "https://www.cnbc.com/2026/12/01/anthropic-ai-math-security-shortcut.html",
  mythos: "https://dev.to/alifar/anthropic-says-claude-mythos-preview-found-cryptography-implementation-weaknesses-2dhk",
  filippo: "https://words.filippo.io/right-answers/",
  cnsa: "https://postquantum.com/cnsa-2-0/complete-guide/",
  xaes: "https://github.com/C2SP/C2SP/blob/main/XAES-256-GCM.md",
  crate: "https://github.com/RustCrypto/AEADs/tree/master/xaes-256-gcm",
  adp: "https://support.apple.com/guide/security-pdf/advanced-data-protection-for-icloud-sec973254c5f/web",
  rfc10024: "https://datatracker.ietf.org/doc/rfc10024/",
  appleTls: "https://support.apple.com/en-us/122756",
  openssh: "https://www.openssh.org/txt/release-10.0",
  cloudflare: "https://blog.cloudflare.com/post-quantum-roadmap/",
  nist: "https://csrc.nist.gov/pubs/ir/8547/final",
};

function A({ href, children }: { href: string; children: React.ReactNode }) {
  return <a href={href}>{children}</a>;
}

export default function EncryptionAfterAi() {
  return (
    <>
      <p className="lede">
        In the first weeks of December, the U.S. government and the biggest AI labs said much the same thing: AI models
        have started finding real weaknesses in some of the cryptography that protects the internet. This post sets out
        what was actually said, what it touches and what it doesn't, how public-key cryptography is being upgraded,
        how to tell whether your app needs it, and how we built Huckit's newest feature with all this in mind.
      </p>

      <h2>What happened</h2>
      <p>
        <strong>December 2.</strong> The Office of the National Cyber Director, the NSA and CISA put out a{" "}
        <A href={SRC.statement}>joint statement</A>. It says the newest frontier models "have demonstrated the
        capability to solve some of the most complex and previously unsolved problems in the field of mathematics," and
        that AI companies "have disclosed discoveries that impact the security of some cryptography currently in use."
        Its assessment is that these advances "do not present an immediate and widespread threat to that cryptography,"
        but it asks industry and government to "expeditiously upgrade" anyway. It doesn't name an algorithm.
      </p>
      <p>
        <strong>The labs.</strong> Anthropic and OpenAI each said they had found weaknesses in some of the math that
        encryption relies on (<A href={SRC.thn}>The Hacker News</A>, <A href={SRC.techcrunch}>TechCrunch</A>). Neither
        has named what's affected. The New York Times reported, as The Hacker News relays it, that the findings involve
        an attack on "a weaker variant of elliptic curve cryptography." Separately, <A href={SRC.cnbc}>CNBC</A>{" "}
        reported that an unreleased Claude model helped find a theoretical quantum algorithm that attacks the problems
        behind two U.S. post-quantum standards, ML-KEM and ML-DSA, more efficiently. An expert CNBC quoted said it's
        still too costly to threaten those standards at their current settings, and other coverage says they aren't
        affected at all. The reports don't fully agree, and the details haven't been published.
      </p>
      <p>
        <strong>December 8.</strong> Anthropic's <A href={SRC.aup}>Usage Policy</A> gained a section titled "Do Not
        Develop Cryptographic Attacks." It bars using Claude to "develop novel or improved methods to break widely used
        cryptography deployed in real-world systems," or to solve the math problems that cryptography relies on.
        Learning about cryptography, explaining published work, and using or implementing it are still allowed.
      </p>
      <p>
        <strong>Earlier, in April,</strong> Anthropic reported that a preview model had found bugs in libraries that
        implement TLS, AES-GCM and SSH (<A href={SRC.mythos}>summarized here</A>). Those were mistakes in code, not in
        the math.
      </p>

      <h2>What it touches, and what it doesn't</h2>
      <p>
        Every weakness in the math reported so far is in <em>public-key</em> cryptography: the elliptic-curve and lattice math that
        lets two strangers agree on a key, or check a signature, without ever having met. That's where the hard math
        problems are, and it's what the government statement and Anthropic's new policy talk about.
      </p>
      <p>
        None of the reports describes a weakness in the design of <em>symmetric</em> ciphers like AES, where both sides
        already share a key, or of hash functions like SHA-2. Even a quantum computer only halves their strength: a 256-bit key would
        become about as hard to guess as a 128-bit key is today, which is why the NSA's{" "}
        <A href={SRC.cnsa}>CNSA 2.0</A> suite keeps AES-256 as its symmetric cipher. In his{" "}
        <A href={SRC.filippo}>October guide</A>, the cryptographer Filippo Valsorda puts it plainly: "symmetric
        cryptography is going to be fine."
      </p>
      <p>
        The nearer risk is code. A model that can find a flaw in the math can find a flaw in the software around it, and
        much faster than before. The April report was about implementations, not algorithms, and implementations are
        where most real-world breaks have always come from.
      </p>
      <p>So if you build software that keeps secrets, the practical lessons are short:</p>
      <ul>
        <li>Don't use public-key cryptography where you don't need it. Below is a way to tell when you do.</li>
        <li>For data at rest, use 256-bit keys and a mode that's hard to misuse.</li>
        <li>Use well-reviewed code, and test it against published answers.</li>
        <li>Label what you write with a format version, so you can change the cipher later without guessing.</li>
        <li>
          Ask how long each secret has to stay secret. If it has to outlast today's key exchange, don't let it depend
          on that key exchange alone.
        </li>
      </ul>

      <h2>How public-key cryptography is being fixed</h2>
      <p>
        The upgrade is already under way, and most of it happens below your code. It has three parts.
      </p>
      <p>
        <strong>Hybrid key exchange, already on by default.</strong> Key exchange is how two machines agree on a
        session key. Its post-quantum version runs two exchanges side by side: the familiar elliptic-curve one
        (X25519) and the post-quantum one (ML-KEM-768), and the session key is derived from both. In August the
        IETF published it for TLS as <A href={SRC.rfc10024}>RFC 10024</A>. In NIST's words, the point of a hybrid is
        that "derived keys remain secure if at least one of the component schemes is secure." That matters this month in particular.
        The December reports touch an elliptic-curve variant and, in theory, the lattice problems under ML-KEM. A
        hybrid fails only if both halves do. Apple's TLS connections on{" "}
        <A href={SRC.appleTls}>macOS Tahoe 26 and iOS 26</A> already offer it, and{" "}
        <A href={SRC.openssh}>OpenSSH 10.0</A> has used the SSH version by default since April 2025.
      </p>
      <p>
        <strong>Signatures next, more slowly.</strong> Key exchange came first because of "harvest now, decrypt
        later": traffic recorded today can be decrypted whenever the math falls, so it needed protecting years
        ahead. A signature only has to hold up while someone is still checking it, which bought time. But the keys
        that last, like a certificate authority's root or the key that signs software updates, have to be replaced
        before anyone can forge with them, and every system that checks them has to change at the same time.{" "}
        <A href={SRC.cloudflare}>Cloudflare</A>, which already uses post-quantum encryption for most of its
        products, targets 2029 to be fully post-quantum "including, crucially, post-quantum authentication."
      </p>
      <p>
        <strong>A deadline.</strong> NIST's final transition report, <A href={SRC.nist}>IR 8547</A>, published
        October 27, deprecates RSA, ECDSA, EdDSA and elliptic-curve Diffie-Hellman after 2030, at every approved
        strength, and disallows them under NIST standards after 2035. It names ML-KEM-768 as the default for key
        exchange. It expects hybrids to be "temporary measures that lead to a second transition" to post-quantum
        alone. It says NIST's symmetric standards are "significantly less vulnerable to known quantum attacks" than
        its public-key ones, and the only symmetric algorithms it retires are those below 128 bits. Federal systems
        that hold sensitive data have an earlier date: post-quantum key exchange by December 31, 2030.
      </p>
      <p>
        For someone building an app, that means the platform brings most of the upgrade. If your app talks to its
        server through the system's TLS, an OS update made it offer hybrid key exchange, and it gets it once your
        server or CDN supports it too. On a Mac, <code>nscurl --tls-diagnostics</code> against your URL shows which
        one a server picks. What won't upgrade itself is
        what you built yourself: a custom handshake, tokens signed with RSA or ECDSA, a key wrapped with RSA and
        stored in a format that doesn't say so. Those are the places to list now.
      </p>

      <h2>Does your app need public-key cryptography?</h2>
      <p>
        Public-key cryptography solves problems that symmetric cryptography can't. Two parties who have never shared
        a secret can talk privately. One party can prove something to many others without giving them the power to
        fake it. If your app has neither problem, the public-key parts add risk and do no work. Ask these questions
        in order:
      </p>
      <ul>
        <li>
          <strong>Can both ends get the same key beforehand, over a channel you already trust?</strong> Examples are
          one person's own devices, a server and its own database, or two services you deploy from the same secret
          store. If so, a shared 256-bit key is simpler, and nothing in December's news touches it. Huckit's
          session sync is this case.
        </li>
        <li>
          <strong>Do strangers need to talk?</strong> A browser reaching your server for the first time, or a user
          sending a file to someone they've never met, has no earlier channel to carry a key. That needs key
          exchange. Use TLS or another well-reviewed protocol rather than building one from parts.
        </li>
        <li>
          <strong>Must whoever checks be unable to forge?</strong> With a shared key (an HMAC), anyone who can check
          a tag can also make one. That's fine when the checker is you, as with a session cookie your own server
          issues and reads. It isn't fine for an update that many machines check, or a token a third party checks.
          Those need signatures.
        </li>
        <li>
          <strong>Must you be able to encrypt something you can't decrypt?</strong> One example is a server that
          collects uploads it should never read. Another is a backup encrypted to a key kept offline. Encrypting to
          a public key fits, and the private key stays somewhere else.
        </li>
        <li>
          <strong>Must a stolen key leave past data safe?</strong> That property is forward secrecy. Each session
          gets a fresh key that's thrown away afterwards, and the fresh keys come from a public-key exchange. One
          long-lived shared key doesn't give you this: whoever steals it can read everything it ever protected.
        </li>
      </ul>
      <p>
        If any answer points to public-key cryptography, use it, and follow the same rules each time. Use a
        platform protocol rather than raw primitives. Choose hybrid key exchange where it's offered. Use the
        public-key step only to set up a short-lived symmetric key. Label your formats, so the algorithm can change
        when NIST's dates arrive.
      </p>
      <p>
        Huckit falls on both sides. Getting the app relies on public-key cryptography, as it should. The first
        download is signed with our Apple Developer ID and notarized by Apple, and macOS checks both before it
        opens: every Mac can check that signature, and none can forge it. Later updates come from GitHub over TLS
        and are checked against the SHA-256 checksum GitHub reports for the release. Session sync is the other
        side: one person, a few Macs, and a key you can carry yourself.
      </p>

      <h2>How we're approaching it in Huckit</h2>
      <p>
        Huckit{" "}
        <a href="https://github.com/wayjake/huckit/releases/tag/v0.1.0-beta.11">0.1.0-beta.11</a> lists the Claude
        sessions open on your other Macs (turn it on in Preferences). Each Mac writes a small file about its
        sessions to a folder your Macs share, such as iCloud Drive or a Syncthing folder. The file holds what you asked,
        what Claude said last, and which branch it's on. That means your prompts sit on someone else's server, so we
        designed it for the situation above.
      </p>
      <ul>
        <li>
          <strong>No public-key cryptography at all.</strong> Your Macs share one 256-bit key, made from the system's
          random source and kept in each Mac's keychain. You carry it to your other Mac yourself, as a code you paste in
          Preferences. With no key exchange, the kind of math December's news was about has nothing here to attack. The
          cost is one copy and paste per Mac.
        </li>
        <li>
          <strong>XAES-256-GCM.</strong> Each file is encrypted with <A href={SRC.xaes}>XAES-256-GCM</A>, which is
          AES-256 in GCM mode with a fresh random 192-bit nonce every time. Nonces that long can be picked at random
          with no realistic chance of repeating, which removes the classic way GCM goes wrong. It's what Valsorda's
          guide recommends for this job. It's built from AES-256, but XAES itself isn't on the CNSA list.
        </li>
        <li>
          <strong>Tested against published answers.</strong> We use <A href={SRC.crate}>RustCrypto's implementation</A>{" "}
          and check it against the official C2SP test vectors on every build, so a library update can't quietly change
          the cipher.
        </li>
        <li>
          <strong>Versioned and bound to its Mac.</strong> Every file starts with its format, so a future cipher can sit
          beside this one. Each file is also tied to the Mac that wrote it: one copied over another Mac's won't open.
        </li>
        <li>
          <strong>Trimmed, and no credentials in remote URLs.</strong> Prompts and messages are trimmed, user names and tokens are removed from git
          remote URLs before anything is written, and the key never goes in the shared folder.
        </li>
      </ul>
      <p>And plainly, what it doesn't do:</p>
      <ul>
        <li>Whoever stores the folder can still see each file's name (a random ID), its size, and when it changed.</li>
        <li>The key doesn't rotate yet, and you move it between Macs by hand.</li>
        <li>
          There's no forward secrecy. Anyone who gets the key can read every file it has encrypted, which is the
          price of leaving out key exchange.
        </li>
        <li>The XAES-256-GCM library is young: version 0.1.0.</li>
        <li>
          We plan to let iCloud Keychain carry the key for you. That's end-to-end encrypted, but it relies on Apple's
          own cryptography, including the public-key kind, so the code you paste will stay as an option.
        </li>
      </ul>
      <p>
        If your Macs share an iCloud Drive folder, you can add a second layer by turning on{" "}
        <A href={SRC.adp}>Advanced Data Protection</A> (System Settings › your name › iCloud › Advanced Data
        Protection). iCloud then encrypts the folder end to end as well. Huckit encrypts its files either way.
      </p>
      <p>
        None of this is unbreakable, and we won't claim it is. The goal is narrower: keep the parts that AI is getting
        good at breaking out of the design, and keep what's left small, well tested and easy to replace.
      </p>

      <h2>Sources</h2>
      <ul className="sources">
        <li>
          <A href={SRC.statement}>ONCD, NSA and CISA: Joint Statement on Recent Advances in Cryptographic and
          Cybersecurity Capabilities</A>, December 2, 2026
        </li>
        <li>
          <A href={SRC.aup}>Anthropic Usage Policy</A>, effective December 8, 2026
        </li>
        <li>
          <A href={SRC.thn}>The Hacker News: Anthropic bans use of Claude AI to develop new attacks on widely used
          cryptography</A>
        </li>
        <li>
          <A href={SRC.techcrunch}>TechCrunch: Anthropic bans use of Claude to research vulnerabilities in widely used
          encryption</A>, December 8, 2026
        </li>
        <li>
          <A href={SRC.cnbc}>CNBC: Anthropic says cryptography standards are vulnerable, but it poses no immediate
          threat</A>, December 1, 2026
        </li>
        <li>
          <A href={SRC.mythos}>DEV Community: Anthropic says Claude Mythos Preview found cryptography implementation
          weaknesses</A>
        </li>
        <li>
          <A href={SRC.filippo}>Filippo Valsorda: (Post-Quantum) Cryptographic Right Answers</A>, October 2026
        </li>
        <li>
          <A href={SRC.cnsa}>CNSA 2.0: a guide to the NSA's post-quantum requirements</A>
        </li>
        <li>
          <A href={SRC.xaes}>C2SP: XAES-256-GCM</A>
        </li>
        <li>
          <A href={SRC.nist}>NIST IR 8547: Transition to Post-Quantum Cryptography Standards</A>, October 27, 2026
        </li>
        <li>
          <A href={SRC.rfc10024}>RFC 10024: Post-Quantum Traditional (PQ/T) Hybrid Key Agreement Mechanisms for TLS
          1.3</A>, August 2026
        </li>
        <li>
          <A href={SRC.appleTls}>Apple: Prepare your network for quantum-secure encryption in TLS</A>, June 18, 2026
        </li>
        <li>
          <A href={SRC.openssh}>OpenSSH 10.0 release notes</A>, April 9, 2025
        </li>
        <li>
          <A href={SRC.cloudflare}>Cloudflare: Cloudflare targets 2029 for full post-quantum security</A>
        </li>
      </ul>
    </>
  );
}
