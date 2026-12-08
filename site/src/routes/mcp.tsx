import { createFileRoute } from "@tanstack/react-router";
import { FeaturePage } from "../components/feature-page";
import { pageHead } from "../seo";

export const Route = createFileRoute("/mcp")({
  head: () =>
    pageHead({
      path: "/mcp",
      title: "MCP server · woven",
      description:
        "woven has a built-in MCP server: Claude Code, Codex or any MCP client can work in woven from outside, in Agent Spaces, with the access you choose.",
    }),
  component: Mcp,
});

function Mcp() {
  return (
    <FeaturePage
      label="MCP server"
      title="Your own agent, working in woven."
      lede="woven has a built-in MCP server, so Claude Code, Codex or any MCP client can work in it from outside, in tabs of its own."
      sections={[
        {
          say: (
            <>
              Turn it on. <span>Pick how far it may go.</span>
            </>
          ),
          body: (
            <>
              <p>
                In Settings › Providers, under Default model &amp; external tools, turn on “Let apps
                connect over MCP”. Outside MCP clients can then work in your Agent Spaces. An app
                that connects needs no further confirmation while it is on, and turning it off ends
                their sessions.
              </p>
              <p>
                “Default access for apps” sets what a newly connected app may do until you change
                it. It starts at <b>Look only</b>, which opens and reads pages; the other two levels
                are the ones a thread has, <b>Work on pages</b> and <b>Full access</b>.{" "}
                <a href="/help">Help</a> says what each allows.
              </p>
            </>
          ),
        },
        {
          say: (
            <>
              Two ways to connect. <span>Or the command line.</span>
            </>
          ),
          body: (
            <>
              <p>
                <b>Copy MCP config</b> puts a JSON <code>mcpServers</code> entry on your clipboard.
                Paste it into the MCP settings of Claude Code, Codex or any other MCP client. If
                woven hasn't set one up yet, the first press does, and the next copies it.
              </p>
              <p>
                <b>Install CLI</b> installs woven's command line, so a terminal or an agent can
                drive woven with the <code>woven</code> command instead.
              </p>
            </>
          ),
        },
        {
          say: (
            <>
              Sessions, never secrets. <span>Whichever client it is.</span>
            </>
          ),
          body: (
            <p>
              No tool lets an agent run its own JavaScript in a page, and no agent can open pages
              outside http(s). Settings › Activity Log lists what each agent did.
            </p>
          ),
        },
      ]}
      asked={["Can my own agent use woven?", "Can a thread see my passwords?", "Is woven free?"]}
    />
  );
}
