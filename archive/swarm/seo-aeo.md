# Spotlight (Ubuntu) — SEO + AEO draft

Status: DRAFT for review. Every URL uses `https://example.com/` as a
placeholder. Replace it everywhere once the real domain is chosen (see
"Decisions needed" at the end). Product name `Spotlight` is also
temporary: the repo README titles itself "spotlight (temporary name)".

Sources this draft mirrors, all read in full for the cited parts:

- `/home/akhil/muse-exp/neverland-meetings/docs/index.html` lines 1-91
  (head: title, description, canonical, OpenGraph, Twitter, JSON-LD
  `@graph`) and lines 1039-1315 (body: one `h1`, `h2` sections, `h3`
  feature tiles and FAQ questions, one informative hero `img` alt,
  decorative stages marked `aria-hidden="true"`).
- `/home/akhil/muse-exp/neverland-meetings/docs/robots.txt` (14 named
  AI crawlers allowed explicitly, plus `User-agent: *`, plus a
  `Sitemap:` line).
- `/home/akhil/muse-exp/neverland-meetings/docs/sitemap.xml` (single
  URL, ISO `lastmod`).
- `/home/akhil/muse-exp/neverland-meetings/docs/llms.txt` (H1 name,
  blockquote summary, `Base URL:` line, `## What it is` with key
  facts, `## Install`, `## FAQ highlights`, `## Links`).
- `/home/akhil/muse-exp/neverland-meetings/docs/admin.html` lines 1-8
  (non-public page precedent: `noindex, nofollow` robots meta).
- `/home/akhil/muse-exp/spotlight-ubuntu/README.md` (product facts in
  prose: Alt+Space, apps/files/calculator/web/system actions, Rust +
  GPUI, daemon over `$XDG_RUNTIME_DIR/spotlight.sock`, no Python/GTK).
- `/home/akhil/muse-exp/spotlight-ubuntu/src/main.rs` (`toggle`,
  `bind`, `unbind`, `daemon`, `quit`; GNOME custom-keybinding path;
  app id `spotlight`).
- `/home/akhil/muse-exp/spotlight-ubuntu/src/providers.rs` lines
  524-653 (11 system actions; web prefixes `g `, `yt `, `gh `;
  calculator hit copies the result; plain queries fall back to a
  Google search hit; max 6 apps and 6 files).
- `/home/akhil/muse-exp/spotlight-ubuntu/Cargo.toml` (name `spotlight`,
  version `0.1.0`, description "Spotlight-style launcher for Ubuntu.
  Rust + GPUI.").
- `/home/akhil/muse-exp/spotlight-ubuntu/docs/swarm/website-copy.md`
  lines 209-277 (Task B: six FAQ questions and answers, honest-status
  line, and guardrails — no blur claim, no licence claim yet,
  lowercase working name).

Task B's draft was read at
`/home/akhil/muse-exp/spotlight-ubuntu/docs/swarm/website-copy.md`
lines 209-255 (its six FAQ questions and answers, under the heading
"Before you install."). The FAQPage schema in section 4 uses exactly
those six questions and answers, so the schema matches the visible
page text Task B drafted. Its guardrails (lines 266-277) are also
honoured: say "translucent panel", never claim backdrop blur, print
no licence until one is chosen, promise no clipboard history or
conversions, and keep the working name lowercase `spotlight` until
the final name is set.

## 1. Title tag and meta description — 3 options

Pick one pair. Option A is the direct mirror of the OpenDialogue
pattern (`Name — descriptor for platform`) and is the recommendation.

### Option A (recommended) — name + descriptor

```html
<title>Spotlight — A fast launcher for Ubuntu</title>
<meta name="description" content="Spotlight is a Spotlight-style launcher for Ubuntu. Search apps and files, calculate, search the web and run system actions from Alt+Space. Rust, no Electron.">
```

### Option B — benefit-led

```html
<title>Spotlight for Ubuntu — Search everything with Alt+Space</title>
<meta name="description" content="Press Alt+Space and search apps, files and the web, do maths and toggle dark mode without leaving the keyboard. A native Rust launcher for Ubuntu and GNOME.">
```

### Option C — replacement-led (targets Ulauncher switchers)

```html
<title>Spotlight — A Ulauncher alternative in native Rust</title>
<meta name="description" content="A Ulauncher-style launcher for Ubuntu rewritten in Rust with GPUI. Fuzzy app and file search, calculator, web prefixes and system actions. No Python, no GTK, no Electron.">
```

Recommendation: ship Option A. It keeps the brand first, matches the
sibling site exactly, and the canonical/OG tags below already repeat
it. Use Option B only if the H1 ends up different from the title.
Option C is the strongest search-intent variant, but it borrows a
competitor name into the title tag, so decide deliberately (see
"Decisions needed").

Also mirror the OpenDialogue head extras, adapted:

```html
<meta name="author" content="[PUBLISHER — TBD, see decisions]">
<meta name="robots" content="index, follow">
<meta name="theme-color" content="#0a0a0b">
<link rel="icon" type="image/svg+xml" href="favicon.svg">
<link rel="apple-touch-icon" href="apple-touch-icon.png">
<link rel="describedby" type="text/plain" href="llms.txt">
```

## 2. Canonical

Placeholder only — do not ship `example.com`. OpenDialogue declares an
absolute canonical plus matching `og:url`; do the same once the domain
exists:

```html
<!-- TBD: replace example.com with the real domain before launch -->
<link rel="canonical" href="https://example.com/">
```

Rules when the real domain is picked: one canonical on the home page
pointing at itself (trailing slash, https), the same URL in `og:url`,
in the JSON-LD `url` fields, in `sitemap.xml`, and in the `Sitemap:`
line of `robots.txt`. If the site grows subpages, each gets its own
self-canonical; never canonicalise a page to the home page.

## 3. OpenGraph and Twitter tags

Direct adaptation of OpenDialogue lines 12-25. `og:type` — OpenDialogue
uses `website` even though the app is software; keep `website` for the
landing page (the `SoftwareApplication` type lives in JSON-LD, not OG).

```html
<meta property="og:type" content="website">
<meta property="og:site_name" content="Spotlight">
<meta property="og:title" content="Spotlight — A fast launcher for Ubuntu">
<meta property="og:description" content="Spotlight is a Spotlight-style launcher for Ubuntu. Search apps and files, calculate, search the web and run system actions from Alt+Space. Rust, no Electron.">
<meta property="og:url" content="https://example.com/">
<meta property="og:image" content="https://example.com/og.jpg">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Spotlight launcher window open over the Ubuntu desktop: a centred search panel with fuzzy app results and footer key hints">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="Spotlight — A fast launcher for Ubuntu">
<meta name="twitter:description" content="Spotlight is a Spotlight-style launcher for Ubuntu. Search apps and files, calculate, search the web and run system actions from Alt+Space. Rust, no Electron.">
<meta name="twitter:image" content="https://example.com/og.jpg">
<meta name="twitter:image:alt" content="Spotlight launcher window open over the Ubuntu desktop: a centred search panel with fuzzy app results and footer key hints">
```

Notes:

- Keep `og:title`, `og:description`, `twitter:title` and
  `twitter:description` identical to the chosen `<title>` and meta
  description, exactly as OpenDialogue does. One source of truth.
- `og.jpg` must be a real 1200x630 share image before launch; until it
  exists, generate it from the hero screenshot rather than pointing at
  a missing file.
- No `twitter:site` handle is set on OpenDialogue, so none is drafted
  here. Add one only if a real project account exists.
- If Option B or C wins in section 1, update all four title and
  description strings above to match.

## 4. JSON-LD — SoftwareApplication + WebSite + FAQPage

One `application/ld+json` block with an `@graph`, mirroring
OpenDialogue. Draft, with placeholders flagged inline as comments in
the notes below the block (JSON itself carries no comments, so the
block is copy-paste ready once placeholders are replaced):

```html
<script type="application/ld+json">
{
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "SoftwareApplication",
      "name": "Spotlight",
      "description": "Spotlight is a Spotlight-style launcher for Ubuntu. It fuzzy-searches installed apps and home-folder files, evaluates calculator expressions, searches the web with g, yt and gh prefixes, and runs system actions such as toggling dark mode from one Alt+Space window. Written in Rust with GPUI; no Python, GTK or Electron.",
      "applicationCategory": "UtilitiesApplication",
      "operatingSystem": "Linux",
      "softwareVersion": "0.1.0",
      "url": "https://example.com/",
      "image": "https://example.com/og.jpg",
      "codeRepository": "https://github.com/[OWNER]/[REPO]",
      "downloadUrl": "https://github.com/[OWNER]/[REPO]/releases/latest",
      "license": "https://github.com/[OWNER]/[REPO]/blob/main/LICENSE",
      "isAccessibleForFree": true,
      "offers": { "@type": "Offer", "price": 0, "priceCurrency": "USD" },
      "author": { "@type": "Organization", "name": "[PUBLISHER]", "url": "https://github.com/[OWNER]" },
      "sameAs": "https://github.com/[OWNER]/[REPO]",
      "featureList": [
        "Open anywhere with Alt+Space, bound through GNOME custom keybindings",
        "Fuzzy search over installed apps from .desktop files, with real app icons",
        "Fuzzy search over a home-folder file index built once at startup",
        "Calculator for expressions such as 2+3*4 and sqrt(16); Enter copies the result",
        "Web search prefixes: g for Google, yt for YouTube, gh for GitHub; plain queries offer Google",
        "System actions: dark mode, sleep, lock, screenshot, terminal, Settings, Wi-Fi, Bluetooth, log out, restart, shut down",
        "Native Rust daemon stays resident over a Unix socket, so repeat opens are instant",
        "Centred translucent panel on GNOME and Wayland; no Python, GTK or Electron"
      ]
    },
    {
      "@type": "WebSite",
      "name": "Spotlight",
      "url": "https://example.com/",
      "publisher": { "@type": "Organization", "name": "[PUBLISHER]", "url": "https://github.com/[OWNER]" }
    },
    {
      "@type": "FAQPage",
      "mainEntity": [
        {
          "@type": "Question",
          "name": "What do I need to get started?",
          "acceptedAnswer": { "@type": "Answer", "text": "Just an Ubuntu computer. Build or install spotlight, run `spotlight bind` once so GNOME connects Alt+Space to the launcher, and you are done. The binding goes through GNOME's custom keybindings, because Wayland does not let ordinary apps grab global keys themselves. Run `spotlight unbind` to remove it again." }
        },
        {
          "@type": "Question",
          "name": "How do I open it after installing?",
          "acceptedAnswer": { "@type": "Answer", "text": "Press Alt+Space, anywhere. The first press starts the background daemon if it is not running; after that, presses show and hide the same panel. Type to search, use Up and Down to move, Enter to open, and Esc to close. Mouse click and hover also work." }
        },
        {
          "@type": "Question",
          "name": "Does the panel blur my desktop behind it?",
          "acceptedAnswer": { "@type": "Answer", "text": "No. The panel is translucent, so the desktop shows through around and behind it, and the frosted look is faked with transparency. True macOS-style backdrop blur is not available to ordinary apps on GNOME/Wayland, and GPUI's blurred background has no Linux implementation. An optional GNOME Shell extension that blurs this window could be added later; it is not shipped today." }
        },
        {
          "@type": "Question",
          "name": "Where does the search look?",
          "acceptedAnswer": { "@type": "Answer", "text": "Three places, all set up before you type: your apps, from the `.desktop` files on the system; your files, from a home-folder index scanned once at startup; and a built-in calculator, for expressions such as `2+3*4` or `sqrt(16)`. Web search is handed to your browser: any query can go to Google, and `g `, `yt ` and `gh ` search Google, YouTube and GitHub." }
        },
        {
          "@type": "Question",
          "name": "Can it toggle dark mode and reach system actions?",
          "acceptedAnswer": { "@type": "Answer", "text": "Yes. Type `dark` and press Enter to toggle dark mode. The same list holds sleep, lock, shut down, restart and log out, Wi-Fi and Bluetooth toggles, a screenshot, a terminal, and Settings." }
        },
        {
          "@type": "Question",
          "name": "What is not in it yet?",
          "acceptedAnswer": { "@type": "Answer", "text": "Clipboard history, unit and currency conversion, and ranking results by recent or frequent use are planned, not built — they are listed as next steps, so this page does not promise them. The optional blur extension above is in the same boat. To stop the daemon, run `spotlight quit`. To remove the Alt+Space binding, run `spotlight unbind`." }
        }
      ]
    }
  ]
}
</script>
```

Placeholder notes (do not ship literally):

- `applicationCategory`: OpenDialogue uses `MultimediaApplication`.
  For a launcher, `UtilitiesApplication` fits best. Google does not
  restrict the value; keep it a single schema.org category string.
- `[OWNER]/[REPO]`, `[PUBLISHER]`: no GitHub remote or licence file
  exists in this repo today, so every GitHub URL above is a slot, not a
  fact. Do not publish `downloadUrl` or `license` until both are real.
- There is deliberately no licence question in this FAQPage. Task B's
  guardrail says print no licence until one is chosen, and no LICENSE
  file exists yet. Add a licence question only together with the
  visible FAQ, once a licence is picked.
- FAQ answers in JSON-LD must match the visible FAQ on the page
  (same questions, same answers). OpenDialogue keeps them identical.
- `softwareVersion` `0.1.0` matches `Cargo.toml` today; bump it with
  releases or drop the field.

## 5. robots.txt draft

Copied structure from OpenDialogue `robots.txt`: wildcard allow, then
each AI crawler named and allowed (the named groups change nothing
while the wildcard allows everything, but they are an explicit
welcome signal), then the sitemap line. Swap the domain at launch.

```text
# Spotlight — robots.txt
# All crawlers welcome, including AI search and answer engines.

User-agent: *
Allow: /

User-agent: GPTBot
Allow: /

User-agent: OAI-SearchBot
Allow: /

User-agent: ChatGPT-User
Allow: /

User-agent: ClaudeBot
Allow: /

User-agent: Claude-User
Allow: /

User-agent: Google-Extended
Allow: /

User-agent: PerplexityBot
Allow: /

User-agent: Perplexity-User
Allow: /

User-agent: Applebot-Extended
Allow: /

User-agent: Meta-ExternalAgent
Allow: /

User-agent: cohere-ai
Allow: /

User-agent: CCBot
Allow: /

User-agent: Amazonbot
Allow: /

Sitemap: https://example.com/sitemap.xml
```

Decision embedded here: this draft opts in to AI training and answer
crawlers, exactly as OpenDialogue does. If the project does not want
training crawlers (CCBot, GPTBot) but does want answer engines, split
the list before launch and say so in the site FAQ. Do not silently
flip this later without updating `llms.txt` expectations.

Also keep the OpenDialogue `admin.html` precedent in mind: any future
non-public page gets `<meta name="robots" content="noindex, nofollow">`
in its head, and a `Disallow:` line here if it must not be crawled at
all. There is no admin page in this project today, so none is drafted.

## 6. sitemap.xml draft

Single URL today, mirroring OpenDialogue. Regenerate `lastmod` at
every deploy; do not hand-edit dates in afterwards.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url>
    <loc>https://example.com/</loc>
    <lastmod>2026-12-13T00:00:00+00:00</lastmod>
  </url>
</urlset>
```

If subpages appear (docs, changelog, FAQ as its own page), add one
`<url>` per canonical page. Anchor-only sections (`#features`,
`#faq`) do not get their own entries.

## 7. llms.txt draft

Same skeleton as OpenDialogue `llms.txt`: `# Name`, blockquote
summary, `Base URL:`, `## What it is` with key facts, install or build,
FAQ highlights, links. Draft:

```markdown
# Spotlight

> A Spotlight-style launcher for Ubuntu, written in Rust with GPUI. Press Alt+Space anywhere to fuzzy-search apps and files, calculate, search the web and run system actions from one centred panel. No Python, no GTK, no Electron, no account.

Base URL: https://example.com/

## What it is

Spotlight is a desktop launcher for Ubuntu on GNOME. One long-lived daemon owns a centred, borderless, translucent window; a tiny client command toggles it over a Unix socket, so repeat opens are fast. The app and file index is scanned once on a worker thread at startup and searched in memory.

Key facts:

- Platform: Linux desktop, Ubuntu with GNOME and Wayland. Alt+Space is bound through GNOME custom keybindings because Wayland does not let ordinary apps grab global keys.
- Built with: Rust and GPUI (gpui-kit 0.13). No Python, GTK or Electron, unlike Ulauncher, which it replaces.
- Search: installed apps from .desktop files and files from a home-folder index, both fuzzy-matched with real app icons where available.
- Calculator: type maths like `2+3*4`, `200*10%` or `sqrt(16)`; Enter copies the result. Percentages, `pi` and `e` are supported.
- Web: any query offers a Google search in your default browser. Prefixes `g `, `yt ` and `gh ` search Google, YouTube and GitHub directly.
- System actions: toggle dark mode, sleep, lock screen, screenshot, open terminal, open Settings, toggle Wi-Fi, toggle Bluetooth, log out, restart, shut down.
- Keys: Up and Down to move, Enter to open or copy, Esc to close. Mouse click and hover also work.
- Data and privacy: no account, no telemetry. The index lives in memory; the only runtime file is the control socket at `$XDG_RUNTIME_DIR/spotlight.sock`. Only web searches leave the machine, and only when you pick one.
- Appearance: a 720px translucent panel anchored near the top third of the screen, faking the frosted look with alpha because GPUI blur has no Linux implementation yet.
- Current version: 0.1.0. Licence: [TBD — no LICENSE file in the repo yet].

## Install and use

```bash
cargo build --release
./target/release/spotlight bind   # bind Alt+Space in GNOME settings
```

Optional: link `packaging/spotlight.service` with `systemctl --user` to start the daemon at login. Day to day: `spotlight toggle` shows or hides the launcher, `spotlight unbind` removes the shortcut, and `spotlight quit` stops the daemon.

## FAQ highlights

- What do I need to get started? Just an Ubuntu computer. Build or install spotlight, run `spotlight bind` once so GNOME connects Alt+Space to the launcher, and you are done.
- How do I open it after installing? Press Alt+Space, anywhere. The first press starts the background daemon if it is not running; after that, presses show and hide the same panel.
- Does the panel blur my desktop behind it? No. The panel is translucent and the frosted look is faked with transparency; true backdrop blur is not available to ordinary apps on GNOME/Wayland today.
- Where does the search look? Apps from `.desktop` files, files from a home-folder index scanned once at startup, and a built-in calculator. Web search goes to your browser via Google or the `g `, `yt ` and `gh ` prefixes.
- Can it toggle dark mode and reach system actions? Yes. Type `dark` and press Enter; the same list holds sleep, lock, shut down, restart, log out, Wi-Fi and Bluetooth toggles, a screenshot, a terminal, and Settings.
- What is not in it yet? Clipboard history, unit and currency conversion, recent-or-frequent ranking, and the optional blur extension are planned, not built. Run `spotlight quit` to stop the daemon and `spotlight unbind` to remove the binding.

## Links

- [Spotlight website](https://example.com/): product page with screenshots, feature tour and build instructions
- [GitHub repository](https://github.com/[OWNER]/[REPO]): source code [TBD]
- [README](https://github.com/[OWNER]/[REPO]/blob/main/README.md): usage, build notes and how it works [TBD]
- [[PUBLISHER] on GitHub](https://github.com/[OWNER]): the publishing organization [TBD]
```

Keep the blockquote summary and the FAQ highlights word-for-word in
step with the meta description and the on-page FAQ. Answer engines
quote `llms.txt` verbatim, so drift here becomes wrong citations.

## 8. H1 and H2 outline

Mirror OpenDialogue: exactly one `h1`, three `h2` sections, `h3` for
feature tiles and for each FAQ question, section ids `features`,
`privacy`-equivalent and `faq` for nav anchors. Suggested outline
(headings are questions or promises, not marketing fragments, so the
outline alone tells an answer engine what the page proves):

- `h1` — Everything on your Ubuntu desktop, one keystroke away.
  Subhead (`p`, not a heading): "Press Alt+Space, type a few letters,
  and open the app, file, calculation or action you meant — in a
  native Rust launcher with no Python, GTK or Electron."
  Hero screenshot directly below, with the alt text in section 9.
- `h2` — Built for the way you actually launch things. (`#features`)
  - `h3` — Open anything with Alt+Space.
  - `h3` — Files, found by fuzzy search.
  - `h3` — Maths that copies itself. (calculator; Enter copies)
  - `h3` — The web, with three prefixes. (`g`, `yt`, `gh`)
  - `h3` — System actions, typed not hunted. (dark, lock, wifi…)
- `h2` — Local first. Nothing to sign up for. (`#privacy`)
  Privacy and facts bento, as on OpenDialogue: offline behaviour,
  no account or telemetry, what lives in memory versus on disk,
  Rust/GPUI stack, version and licence once decided.
- `h2` — Before you install. (`#faq`)
  - `h3` — each FAQ question from section 4, as a button inside the
    `h3`, with `aria-expanded` and `aria-controls`, exactly as the
    OpenDialogue FAQ is built. Answers visible in the DOM (no
    JS-only rendering), because FAQ schema must match visible text.

One `h1` per page, in order, no skipped levels. Do not use the
product name alone as the `h1` if the title tag already carries it;
the `h1` should carry the query intent ("everything… one keystroke")
while the title carries the brand.

## 9. Image alt-text guidance

Rules, taken from how OpenDialogue uses images:

1. Informative screenshots get a descriptive alt that names the
   feature on screen, in one sentence, no "image of" or "screenshot
   of" prefix, no keyword stuffing. Their hero alt is the model:
   "OpenDialogue main page: spoken-time stats over artwork, meeting
   search and table, Start recording button" — product, surface,
   then the visible regions left to right.
2. Decorative demos (animated tiles, cursor loops, background art)
   get `aria-hidden="true"` on the wrapper and no alt, never a
   text alternative that repeats the caption. OpenDialogue marks
   every bento stage this way.
3. `og:image` and `twitter:image` alts describe the share image
   itself (drafted in section 3), not the page hero.
4. Every informative `img` carries explicit `width` and `height`
   (OpenDialogue sets both on the hero shot) to prevent layout shift.
5. Icon-only links get `aria-label` (OpenDialogue: "Star OpenDialogue
   on GitHub"); decorative SVGs get `aria-hidden="true"`.

Ready-to-use alts for this page (adjust nouns when screenshots exist):

| Image | Alt text |
|---|---|
| Hero launcher screenshot | Spotlight launcher open over the Ubuntu desktop: centred search panel, fuzzy app results with icons, and footer key hints |
| App search close-up | Spotlight results while typing "calc": the Calculator app highlighted above matching applications |
| File search demo | Spotlight file results showing matching documents from the home folder, with full paths as subtitles |
| Calculator demo | Spotlight showing the result of sqrt(16)+1 with the hint that Enter copies the result |
| System actions demo | Spotlight system actions list: toggle dark mode, lock screen, screenshot, Wi-Fi and Bluetooth toggles |
| Share image `og.jpg` 1200x630 | Spotlight launcher window open over the Ubuntu desktop: a centred search panel with fuzzy app results and footer key hints |

Keep alt text under about 125 characters where the image is a
thumbnail, and reuse the hero alt verbatim in `og:image:alt` only
when the share image is cropped from that same screenshot.

## 10. Answer-engine questions (40-word answers)

Eight questions an answer engine is likely to be asked, each with an
answer of exactly 40 words. These double as support replies and as
source sentences for `llms.txt`; keep facts identical to sections 4
and 7. Word counts were verified by script (see evidence note).

1. **What is Spotlight for Ubuntu?**
   Spotlight is a native Rust launcher for Ubuntu and GNOME. Press Alt+Space, type a few letters, and open apps or files, run a calculation, search the web, or trigger a system action like dark mode, all from one centred panel.

2. **How do I open Spotlight on Ubuntu?**
   Run spotlight bind once, then press Alt+Space anywhere in GNOME. The first press starts a small daemon that stays resident; every later press reopens the same window instantly over a Unix socket, and Esc hides it again at any time.

3. **Does Spotlight work offline?**
   Yes. App search, file search, calculations and all eleven system actions run locally with no account and no telemetry. Only web searches leave the machine, and only when you deliberately choose a web result in your default browser right away.

4. **Can Spotlight replace Ulauncher?**
   For core launching, yes. Spotlight covers apps, files, calculator, web prefixes and system actions in the same type-and-Enter flow, without Python or GTK. It is not a plugin platform, so existing Ulauncher extensions will not carry over at all today.

5. **What web searches does Spotlight support?**
   Type g plus a query for Google, yt for YouTube, or gh for GitHub, and pressing Enter opens that site in your default browser. Any other query also offers a plain Google search result at the very bottom of results.

6. **What can the Spotlight calculator do?**
   Type expressions such as 2+3*4, 200*10%, sqrt(16), or values using pi and e, and the answer appears as the first result. Pressing Enter copies the result to your clipboard instead of opening anything else on screen before you continue working.

7. **Where does Spotlight store my data?**
   Nowhere persistent. Spotlight builds its app and file index in memory when the daemon starts and discards it on exit. The only runtime file is the control socket at $XDG_RUNTIME_DIR/spotlight.sock, removed whenever your GNOME session fully ends on this machine.

8. **How do I stop or uninstall Spotlight?**
   Run spotlight quit to stop the resident daemon, and spotlight unbind to remove its Alt+Space entry from GNOME settings. Delete the binary to finish. No settings files, caches, or account data remain anywhere on disk afterwards at all, ever again.

## Decisions needed before this ships

Everything below is a placeholder in the drafts above. Resolve each
one, then do a single find-and-replace pass for `example.com`,
`[OWNER]`, `[REPO]` and `[PUBLISHER]` across sections 1-7.

1. **Product name (blocking).** "Spotlight" is flagged temporary in
   the repo README and collides head-on with Apple Spotlight in
   search. A distinct name changes the title tag, `og:site_name`,
   JSON-LD `name`, the `llms.txt` H1 and every alt text. Decide the
   name first; nothing else here is stable until then.
2. **Domain (blocking).** `example.com` stands in for the canonical,
   `og:url`, `og:image`, JSON-LD `url`/`image`, `sitemap.xml` `loc`,
   the robots `Sitemap:` line and the `llms.txt` Base URL. Pick the
   real domain (a `*.stepwise.studio` subdomain would mirror
   OpenDialogue, but that is a choice, not a given) and replace it
   everywhere at once.
3. **GitHub owner and repo.** No remote exists in this repo today, so
   `codeRepository`, `downloadUrl`, `license` and `sameAs` in the
   schema, and the Links section of `llms.txt`, are slots. Do not
   publish the JSON-LD until the repo is actually public at that URL.
4. **Publisher and author.** OpenDialogue credits Stepwise Studio.
   This repo names no publisher. Confirm whether the same
   organisation publishes this app before copying the author block.
5. **Licence.** There is no `LICENSE` file in this repo yet, so the
   schema `license` URL and the "open source" FAQ answer are
   placeholders (the last FAQ answer is deliberately marked TBD).
   Pick a licence, add the file, then finalise both.
6. **Title option.** Section 1 option C puts "Ulauncher alternative"
   in the title tag. That is a real positioning and trademark-adjacent
   decision, not a copy tweak. Option A avoids naming a competitor.
7. **AI crawler policy.** Section 5 allows training crawlers (GPTBot,
   CCBot) as OpenDialogue does. Confirm that is wanted here; if not,
   split search/answer bots from training bots before launch.
8. **Share image.** `og.jpg` at 1200x630 does not exist yet. It must
   be created and its `og:image:alt` checked against the real crop
   before the OG tags point at it.
9. **Task B FAQ wording (done, keep in sync).** Section 4's FAQPage
   now uses Task B's six questions from `website-copy.md` lines
   213-255 verbatim. If Task B edits its FAQ, re-sync the page, the
   JSON-LD and `llms.txt` so all three match exactly. Also honour its
   guardrail: keep the working name lowercase `spotlight` in visible
   copy and commands until the final name is set.

## Pre-launch checklist

- Replace `example.com`, `[OWNER]`, `[REPO]`, `[PUBLISHER]`; confirm
  no placeholder survives in shipped HTML.
- One chosen title and description pair, identical across `title`,
  `og:title`, `twitter:title` and their description counterparts.
- `og.jpg` exists at 1200x630 and loads over https.
- JSON-LD validates (parse the block; check `FAQPage` against the
  visible FAQ) and `sitemap.xml` parses as XML with a fresh `lastmod`.
- `robots.txt`, `sitemap.xml` and `llms.txt` served at the site root,
  with the real domain in the `Sitemap:` line and `Base URL:`.
- Exactly one `h1`; FAQ answers present in initial HTML, not only
  after JavaScript runs.





`theme-color` `#0a0a0b` is copied from OpenDialogue; keep or change
with the final palette. The `describedby` link to `llms.txt` is an
OpenDialogue line worth copying as-is.
