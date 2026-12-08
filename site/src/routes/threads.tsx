import { createFileRoute } from "@tanstack/react-router";
import { FeaturePage } from "../components/feature-page";
import { pageHead } from "../seo";

export const Route = createFileRoute("/threads")({
  head: () =>
    pageHead({
      path: "/threads",
      title: "Threads · woven",
      description:
        "A thread is a task you hand to your own Claude Code or Codex, which works in tabs of its own in woven while you keep browsing, signed in where you are.",
    }),
  component: Threads,
});

function Threads() {
  return (
    <FeaturePage
      here="/threads"
      label="Threads"
      title="Hand it to your assistant."
      lede="A thread is a task for your own Claude Code or Codex. It works in tabs of its own, signed in where you are, while you keep browsing."
      sections={[
        {
          say: (
            <>
              Press ⇥ to ask. <span>Type a task, then ↩.</span>
            </>
          ),
          body: (
            <>
              <p>
                In the command bar (⌘T), ⇥ opens a thread’s composer in its place, and ⇥ again goes
                back to searching. Write what you want, pick how far it may go, and press ↩ to hand
                it to your own Claude Code or Codex, on your Claude or ChatGPT account. The page
                you’re on goes with the task.
              </p>
              <p>Turn it on in Settings › Threads, with “Let your threads use woven”.</p>
            </>
          ),
          art: {
            src: "/media/woven/features/bar.webp",
            alt: "The command bar over itch.io: a typed ask, set to Search, with Tab to switch to Ask, and a search row under it.",
            after: {
              key: "⇥",
              src: "/media/woven/features/composer.webp",
              alt: "The same bar switched to Ask: the task, with menus for access, the assistant and effort, and a send button.",
            },
          },
        },
        {
          say: (
            <>
              As far as you let it. <span>You set the level, never the thread.</span>
            </>
          ),
          body: (
            <>
              <p>
                Work on pages is the default: a thread won’t send a message as you, pay, order, use
                bank sites or discard unsaved work. Look only opens and reads pages. Full access
                lifts those limits: choose it when you start a thread, in Settings, or for one
                thread when it stops.
              </p>
              <p>
                If a step is refused, the thread stops at once and tells you, and you can raise its
                access. Sites you list as off limits in Settings › Threads stay closed to every
                thread, even with Full access.
              </p>
            </>
          ),
          art: {
            src: "/media/woven/features/stop.webp",
            alt: "woven stopped Claude from clicking Buy Now on itch.io: placing an order isn’t part of Work on pages. Buttons offer Show Page and Give Full access, for this thread only.",
          },
        },
        {
          say: (
            <>
              A Space of its own. <span>Signed in as you.</span>
            </>
          ),
          body: (
            <>
              <p>
                Each thread gets a Space of its own, in the same profile as the Space you started it
                from, so it’s signed in where you are. It shows as a card at the bottom of the
                sidebar: watch its page, take over the tab and hand it back.
              </p>
              <p>
                A thread reads pages, clicks, types, fills and submits forms, and downloads. It runs
                with woven’s tools only: no shell, no files, no web search and no other MCP servers.
              </p>
            </>
          ),
        },
        {
          say: (
            <>
              Never your secrets. <span>It hands you the hard steps.</span>
            </>
          ),
          body: (
            <>
              <p>
                A thread never reads passwords, cookies or autofill. At a sign-in, a code or a
                CAPTCHA it hands the tab to you, and you do that step.
              </p>
              <p>
                Settings lists each agent’s actions and refusals for 30 days, on this computer only:
                page titles and addresses, never page text or what was typed. Private windows don’t
                have threads.
              </p>
            </>
          ),
        },
      ]}
      asked={[
        "What is a thread?",
        "Can a thread see my passwords?",
        "Which assistants work with woven?",
        "Is woven free?",
      ]}
    />
  );
}
