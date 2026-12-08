import { createFileRoute } from "@tanstack/react-router";
import { pageHead } from "../seo";
import { TextPage } from "../components/text-page";
import { SOURCE } from "../downloads";

export const Route = createFileRoute("/privacy")({
  head: () =>
    pageHead({
      path: "/privacy",
      title: "Privacy · woven",
      description:
        "What leaves your computer when you use woven: the pages you open, what a thread sends your assistant, and every service and address woven talks to.",
    }),
  component: Privacy,
});

const GLANCE = [
  {
    heading: "On by default",
    rows: [
      {
        id: "pages",
        what: "Pages and searches",
        when: "As you browse and search, or hold ⇧ on a link for its card",
        to: "Each site, and your search engine",
      },
      {
        id: "security-updates",
        what: "Security updates",
        when: "A minute after launch, then every 5 hours",
        to: "Google",
      },
      {
        id: "updates",
        what: "woven's updates",
        when: "Every 8 hours on a Mac and Windows; through Flatpak on Linux",
        to: "GitHub, or your Flatpak remote",
      },
      {
        id: "ad-block-lists",
        what: "Ad block lists",
        when: "About once a week",
        to: "Each list's host",
      },
    ],
  },
  {
    heading: "Off until you use it or turn it on",
    rows: [
      {
        id: "threads",
        what: "Threads",
        when: "While a thread works, once you sign in to Claude or ChatGPT",
        to: "Anthropic or OpenAI, under your account",
      },
      {
        id: "chrome-web-store",
        what: "Extensions",
        when: "When you use the store; about every 5 hours with one installed",
        to: "Google",
      },
      {
        id: "widevine",
        what: "Protected video",
        when: "On Linux, once you allow it",
        to: "Google",
      },
      {
        id: "sync",
        what: "Sync",
        when: "Only while you're signed in, end‑to‑end encrypted",
        to: "woven's sync server, or your own",
      },
      {
        id: "crash-reports",
        what: "Crash reports",
        when: "Only those you send, or each one once you turn that on",
        to: "Sentry, in the EU",
      },
      {
        id: "daily-count",
        what: "Daily usage count",
        when: "Once a day, only if you turn it on",
        to: "woven's server",
      },
    ],
  },
];

const INDEX: [string, string][] = [
  ["at-a-glance", "At a glance"],
  ["pages", "The pages you open"],
  ["threads", "Threads"],
  ["services", "Every service"],
  ["google", "Signing in with Google"],
  ["network", "Names and proxies"],
  ["never", "Never sent"],
  ["builds", "Other builds"],
  ["site", "This site"],
  ["checked", "How it's checked"],
  ["questions", "Questions and changes"],
];

function Privacy() {
  return (
    <TextPage
      title="Privacy"
      index={INDEX}
      lead={
        <>
          woven needs no account, has no ads, and sells nothing about you. What leaves your computer
          is the pages you open, what a thread sends your own assistant, and the few checks below,
          each with where it goes. If you turn it on, woven also sends one anonymous count a day.
        </>
      }
    >
      <section id="at-a-glance">
        <h2>At a glance</h2>
        <p>What leaves your computer, when, and where it goes. Each links to its details below.</p>
        <table className="glance">
          <colgroup>
            <col className="what" />
            <col className="when" />
            <col className="to" />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">What</th>
              <th scope="col">When</th>
              <th scope="col">Goes to</th>
            </tr>
          </thead>
          {GLANCE.map((group) => (
            <tbody key={group.heading}>
              <tr className="group">
                <th scope="rowgroup" colSpan={3}>
                  {group.heading}
                </th>
              </tr>
              {group.rows.map((row) => (
                <tr key={row.id}>
                  <th scope="row">
                    <a href={`#${row.id}`}>{row.what}</a>
                  </th>
                  <td data-label="When">{row.when}</td>
                  <td data-label="Goes to">{row.to}</td>
                </tr>
              ))}
            </tbody>
          ))}
        </table>
      </section>

      <section id="pages">
        <h2>The pages you open</h2>
        <p>
          A page you open, or preview with Peek, gets what any browser sends it: your IP address,
          the page you asked for and the cookies it set before. woven blocks ads and trackers on
          every site unless you turn that off.
        </p>
        <p>
          When you hold Shift (⇧) on a link, woven asks that link's page for its title, description
          and picture and shows them in a card. It sends no cookies with the request. The picture
          can be on another site. Both sites see your IP address and the address they're asked for,
          before you click. Settings › Links › Link cards turns this off.
        </p>
        <p>
          A search goes to your search engine when you press return: DuckDuckGo (
          <code>duckduckgo.com</code>) unless you choose another for Search with, in Settings.
          Nothing you type in the command bar leaves your computer before you search: woven asks
          your search engine for no suggestions as you type.
        </p>
      </section>

      <section id="threads">
        <h2>Threads</h2>
        <p>
          A thread runs on your own assistant. Signed in to Claude or ChatGPT, woven starts the
          Claude Code or Codex app on your computer, which signs you in itself: woven never sees
          your password, token or code, and the sign-in stays on your computer.
        </p>
        <p>
          While a thread works, its app sends Anthropic or OpenAI what you ask, and what the thread
          reads in its own tabs: the text of their pages, and pictures of them when it needs to see
          one. It goes under your account and your plan, and what that company keeps of it is up to
          its own privacy policy. A thread never sees your other tabs, your passwords or your
          cookies, and a field it reads says only whether it's filled, not what's in it.
        </p>
        <p>
          woven keeps a record of what each agent did and was stopped from doing, with the titles
          and addresses of the pages it opened, for 30 days, on this computer only: never the pages'
          text, what was typed or the conversation, and it's never synced. A private window has no
          threads. Turning off Let your threads use woven ends every thread and starts no new one.
        </p>
        <p>
          Other apps' agents, such as Claude Code in a terminal, reach woven only once you turn on
          Let apps connect over MCP, in Settings › Providers. Each then works as a thread does, in
          its own tabs, and sends what it reads to its own company.
        </p>
      </section>

      <section id="services">
        <h2>Every service woven talks to</h2>
        <dl className="services">
          <dt id="chrome-web-store">The Chrome Web Store, from Google</dt>
          <dd>
            <p>
              Extensions come from the Chrome Web Store. When you visit the store, it sees which
              extensions you have. Installing one you've confirmed fetches its icon from Google's
              image host, and the extension from Google.
            </p>
            <p>
              With a store extension installed, woven checks for its updates soon after launch, then
              about every five hours. The check sends each extension's id and version, and woven's
              version, system and language, without cookies.
            </p>
            <p className="hosts">
              <code>chromewebstore.google.com</code> <code>clients2.google.com</code>{" "}
              <code>clients2.googleusercontent.com</code>
            </p>
          </dd>

          <dt id="security-updates">Chromium's security updates, from Google</dt>
          <dd>
            <p>
              woven is built on ungoogled-chromium, which cuts Chromium's calls to Google. woven
              brings one back, for safety: a check for three components that keep the browser from
              trusting what's known to be bad. They're the list of revoked certificates (CRLSet),
              the certificate authorities and logs Chromium trusts (PKI Metadata), and the
              certificate error helper. It runs a minute after launch, then every five hours.
            </p>
            <p>
              The check names woven's engine version, your operating system and its version, and the
              components it has. It carries no cookies and nothing that ties one check to the next,
              but Google sees your IP address. There's no switch for it, as without it a revoked
              certificate would stay trusted.
            </p>
            <p className="hosts">
              <code className="path">update.googleapis.com/service/update2/json</code>, with
              downloads only from <code>dl.google.com</code>, <code>*.gvt1.com</code> and{" "}
              <code>www.google.com/dl/</code>
            </p>
          </dd>

          <dt id="widevine">Widevine, for protected video on Linux</dt>
          <dd>
            <p>
              On Linux, Netflix and other protected video need Google's Widevine module, which woven
              doesn't ship. Once you allow protected video, woven downloads it, and keeps it up to
              date, from the same Google hosts as the security updates. Removing it in Settings
              stops that. On a Mac, protected video plays in macOS's own web engine, and on Windows
              with Windows' own PlayReady, so woven fetches nothing for it there.
            </p>
          </dd>

          <dt id="ad-block-lists">Ad block lists</dt>
          <dd>
            <p>
              woven blocks ads with uBlock Origin, built in. It ships with its lists, so it blocks
              from the first page, and fetches new ones about once a week from the hosts the lists
              come from. uBlock Origin may also add a list for your language. Those hosts see your
              IP address and that the lists were fetched; the blocking itself happens on your
              computer, so nothing about the pages you visit goes with it. Settings › Privacy ›
              Block ads and trackers turns it off, and a site's own controls turn it off there.
            </p>
            <p className="hosts">
              <code>ublockorigin.github.io</code> <code>ublockorigin.pages.dev</code>{" "}
              <code>cdn.jsdelivr.net</code> <code>raw.githubusercontent.com</code>{" "}
              <code>publicsuffix.org</code> <code>pgl.yoyo.org</code>{" "}
              <code>malware-filter.gitlab.io</code> <code>malware-filter.pages.dev</code>{" "}
              <code>curbengh.github.io</code>
            </p>
          </dd>

          <dt id="updates">woven's updates</dt>
          <dd>
            <p>
              Only a copy that updates itself checks. On a Mac and on Windows, woven reads its
              update feed every 8 hours, sending its version and no profile of your system, and
              downloads an update from woven's releases on GitHub, which hands the file over from
              its own download host. Each update is signed, and woven checks the signature before it
              installs. A copy from the Microsoft Store leaves its updates to the Store. There's no
              switch to stop the checks yet (
              <a href="https://github.com/tielemans-dev/woven/issues/1793">#1793</a>).
            </p>
            <p className="hosts">
              <code className="path">
                github.com/MartinPTielemans/ilo/releases/download/updates/appcast.xml
              </code>{" "}
              <code>release-assets.githubusercontent.com</code>
            </p>
            <p>
              On Linux, only the Flatpak updates, through Flatpak's own remote, as your other
              Flatpak apps do. Installing it fetches the runtime it runs on from Flathub, if you
              don't have it yet.
            </p>
            <p className="hosts">
              <code>dl.flathub.org</code>
            </p>
          </dd>

          <dt id="daily-count">A daily count, only if you turn it on</dt>
          <dd>
            <p>
              Once a day, about 30 seconds after woven opens, or when you come back to it on a new
              day, woven sends one count to woven's server, so its makers know how many copies are
              in use. It says which version of woven you have and whether it's a release or a
              nightly build, your operating system and its major version, and your chip. With it go
              four yes-or-no answers: whether it's the copy's first count since you turned it on,
              and whether it's its first today, this week and this month. woven works those out from
              the date of its last count, which it keeps with the fact that you turned it on.
            </p>
            <p>
              The count has no ID, so no two counts can be tied together or to you. It carries no
              cookies and nothing about your pages, tabs, Spaces, agents, accounts or settings. A
              count that fails isn't sent again until woven next opens that day, and a day woven
              isn't used sends nothing. The server adds it to that day's totals and keeps only the
              numbers, not your IP address or the time. Like any server, it sees the address the
              count comes from; ilo-server doesn't keep or log it, but a proxy in front of it could.
            </p>
            <p>
              It's off until you turn it on: the first switch of the last step when woven first
              opens, or Settings › Privacy › Send a daily usage count, which also turns it off again
              at once. A copy that sent counts before it was off by default stops with the update
              that made it so, and isn't asked again. The count goes to woven's server whichever
              sync server you use, and a build of woven that names no server sends none.
            </p>
            <p className="hosts">
              <code className="path">sync.wovenbrowser.com/v1/daily</code>
            </p>
          </dd>

          <dt id="crash-reports">Crash reports, only the ones you send</dt>
          <dd>
            <p>
              When woven crashes it writes a report on your computer, and the report leaves it only
              if you say so. The next time woven opens, it asks whether to send that one. Settings ›
              Privacy › Send crash reports, off unless you turn it on, sends each one without
              asking, and turning it off deletes those not yet sent.
            </p>
            <p>
              A report is what the crashed part of woven was doing: its threads and their stacks,
              which can hold bits of what it was working on, the code it had loaded, and woven's
              version, its switches, your graphics chip and your extensions' ids. Switches naming
              your folders are left out. It goes to Sentry, in the EU, told to keep no IP address
              with it, and carries no cookies.
            </p>
            <p className="hosts">
              <code>o4512341293334528.ingest.de.sentry.io</code>
            </p>
          </dd>

          <dt id="sync">Sync, only if you sign in</dt>
          <dd>
            <p>
              Sync is off until you sign in to a woven account, in Settings › Sync & Import or when
              woven first opens. Signing in sends your email address, then a code mailed to you or a
              passkey, to the account's server, or you sign in with Google, as{" "}
              <a href="#google">Signing in with Google</a> says. The server is woven's, unless you
              give woven the address of one you run yourself from{" "}
              <a href="https://github.com/MartinPTielemans/ilo-server">its source</a>. woven's runs,
              with its database, on Railway in its EU West region, and mails sign-in codes through
              Cloudflare's email service.
            </p>
            <p>
              Signed in, woven syncs your Spaces and your first profile's bookmarks, passwords and
              open tabs. They're encrypted on your computer with your 24 recovery words, which only
              your devices have, and the server keeps them encrypted and turns away anything that
              arrives unencrypted. Even which site and username a password is for stays hidden.
            </p>
            <p>
              What the server can see is your email address and when your account was made. It knows
              each device by a label naming its operating system, which can include its hardware
              model, such as MacBookPro18,3, with its form factor, its operating system's version
              and when it was last active. A device being added also gives its label and operating
              system. The server also sees a few of Chromium's settings it keeps unencrypted; and,
              for the rest, which kinds of data you sync, how many items, how large, when they
              change and how bookmarks nest, but not their names, addresses or contents. When your
              devices message each other through it, it sees when and how much, not what they say.
            </p>
            <p>
              Like any server, it sees the IP address each request comes from. ilo-server, the
              software it runs, doesn't log addresses, but a proxy in front of it could. Signing out
              stops it all.
            </p>
            <p className="hosts">
              <code>sync.wovenbrowser.com</code>
            </p>
          </dd>
        </dl>
      </section>

      <section id="google">
        <h2>Signing in with Google</h2>
        <p>
          When you choose Continue with Google, Google asks you to sign in and to share your email
          address with woven. woven asks Google for nothing else: the scopes are <code>openid</code>{" "}
          and <code>email</code> only. From Google's answer the account's server reads:
        </p>
        <ul>
          <li>
            <strong>Your Google account's ID</strong>, a number that stays the same if your address
            at Google changes. It's kept, linked to your woven account, so the same Google account
            signs you in next time.
          </li>
          <li>
            <strong>Your email address</strong>, and whether Google has verified it. It becomes your
            account's address, as if you had typed it.
          </li>
          <li>
            <strong>Your organisation's domain</strong>, if your Google account belongs to one. It
            decides whether the address needs a mailed code before an account is made, and isn't
            kept.
          </li>
        </ul>
        <p>
          The server keeps no Google access or refresh token, and asks Google nothing more after
          you're signed in. It never sees your Google password: you type it on Google's own page.
        </p>
        <p>
          Google data is used only to sign you in. It isn't sold, shared with anyone, used for
          advertising, or used to train AI models. woven's use of information received from Google
          APIs adheres to the{" "}
          <a href="https://developers.google.com/terms/api-services-user-data-policy">
            Google API Services User Data Policy
          </a>
          , including the Limited Use requirements.
        </p>
        <p>
          You can remove the Google sign-in from your account at any time. Your mailed code still
          signs you in, and linking Google again then asks for that code once. You can also revoke
          woven's access from{" "}
          <a href="https://myaccount.google.com/connections">your Google account</a>. Deleting your
          account deletes the Google link with the rest.
        </p>
      </section>

      <section id="network">
        <h2>Names, proxies and the rest</h2>
        <p>
          woven finds the sites you visit, and the services above, through your system's DNS, as
          your other apps do. It sends those lookups to no DNS service of its own.
        </p>
        <p>
          Where your system's proxy settings say to find a proxy automatically, as Windows' do by
          default, woven asks your local network for one (<code>wpad</code>), as your system does.
        </p>
        <p>
          woven has no AI service of its own. What a thread sends goes from your own assistant's app
          to its company, as <a href="#threads">Threads</a> says.
        </p>
        <p>
          On a Windows computer joined to a work or school directory, woven can sign you in to your
          organisation's sites with Windows' own Microsoft sign-in, as your organisation set it up.
        </p>
      </section>

      <section id="never">
        <h2>What woven never sends</h2>
        <p>
          Nothing about what you do in woven, and nothing for advertisers: the daily count above
          says only that a copy is in use. Of Google's services, woven brings back only those above:
          no Safe Browsing, no Google sync and no Google metrics.
        </p>
      </section>

      <section id="builds">
        <h2>Someone else's build of woven</h2>
        <p>
          woven is open source, so anyone can build their own. Official builds differ from such a
          fork only in their name and logo, their signing keys and a few addresses: the update feed,
          where crash reports and the daily count go, where ad block lists come from and this site.
          A fork chooses its own. What a fork sends is up to whoever makes it, so read theirs.
        </p>
      </section>

      <section id="site">
        <h2>This site</h2>
        <p>
          wovenbrowser.com sets no cookies and runs no analytics or third-party scripts. Cloudflare
          serves it, and sees each request as any host does.
        </p>
        <p>
          The home page shows woven’s GitHub stars and contributors. This site fetches them from
          GitHub and passes them to your browser, so GitHub never sees your request.
        </p>
      </section>

      <section id="checked">
        <h2>How this list is checked</h2>
        <p>
          A check in woven's code starts woven on a new profile, waits through its first security
          check, opens a page and types a search, then reads every address woven reached. It fails
          if woven asked any host this page doesn't name, or one of those it names only for what you
          turn on. It runs on a Mac, Windows and Linux.
        </p>
      </section>

      <section id="questions">
        <h2>Questions and changes</h2>
        <p>
          Ask on <a href={`${SOURCE}/issues`}>GitHub</a>. Every change to this page is in{" "}
          <a href={`${SOURCE}/commits/main/site/src/routes/privacy.tsx`}>the site's history</a>.
          Last changed 27 November 2026.
        </p>
      </section>
    </TextPage>
  );
}
