// "Encryption after AI": what was announced in December 2026, what it does and
// doesn't touch, and how Huckit's session sync is designed around it. Every
// claim about the news is linked to where it was said; keep it that way.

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
        what was actually said, what it touches and what it doesn't, and how we built Huckit's newest feature with it in
        mind.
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
        <li>Don't use public-key cryptography where you don't need it.</li>
        <li>For data at rest, use 256-bit keys and a mode that's hard to misuse.</li>
        <li>Use well-reviewed code, and test it against published answers.</li>
        <li>Label what you write with a format version, so you can change the cipher later without guessing.</li>
        <li>Store less. What isn't written down can't leak.</li>
      </ul>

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
          <strong>Less to leak.</strong> Prompts and messages are trimmed, user names and tokens are removed from git
          remote URLs before anything is written, and the key never goes in the shared folder.
        </li>
      </ul>
      <p>And plainly, what it doesn't do:</p>
      <ul>
        <li>Whoever stores the folder can still see each file's name (a random ID), its size, and when it changed.</li>
        <li>The key doesn't rotate yet, and you move it between Macs by hand.</li>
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
      </ul>
    </>
  );
}
