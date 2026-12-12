#!/usr/bin/env node
/**
 * oghi card — PR-comment Action (v0.11, parking lot C2).
 *
 * Zero-dependency by design: node20 ships `fetch`, the Action needs no
 * npm install and no committed `dist/` build. The flow:
 *
 *  1. resolve the source id (input or the event repository),
 *  2. verify the live URL renders — status 200 + the `x-oghi-render`
 *     content hash (v0.11) is echoed so re-runs can detect visual drift,
 *  3. create or update ONE sticky comment (marker-commented so the next
 *     run finds and PATCHes it instead of posting a duplicate).
 *
 * Failure policy: any render/API failure fails the step with a clear
 * message on stderr — CI should know its card is broken.
 */

"use strict";

const RENDER_MARKER_PREFIX = "<!-- oghi-card:";

function readInput(name, fallback = "") {
  const key = `INPUT_${name.toUpperCase()}`;
  const value = process.env[key];
  return value && value.trim() ? value.trim() : fallback;
}

function fail(message) {
  console.error(`::error::${message}`);
  process.exit(1);
}

async function main() {
  const apiUrl = readInput("api_url", "https://img.oghi.dev").replace(/\/+$/, "");
  const template = readInput("template", "repo-classic");
  const theme = readInput("theme", "dark");
  const apiKey = readInput("api_key");
  const githubToken = readInput("github_token");
  const commentTag = readInput("comment_tag", "oghi-card");

  const repository = process.env.GH_REPO || process.env.GITHUB_REPOSITORY || "";
  if (!repository) fail("GH_REPO/GITHUB_REPOSITORY is missing — run inside a GitHub repository context.");

  // Source: explicit input, else the event repository itself.
  const source = readInput("source", repository);

  const eventPath = process.env.GITHUB_EVENT_PATH;
  if (!eventPath) fail("GITHUB_EVENT_PATH is missing — this Action only runs inside GitHub events.");
  const event = JSON.parse(await import("node:fs").then((fs) => fs.promises.readFile(eventPath, "utf8")));
  const prNumber = event.pull_request?.number ?? event.number;
  if (!prNumber) fail("No pull request in this event — use the action on pull_request or pull_request_target.");

  // 1. The live URL (no rendering on our side — the product IS the URL).
  const imageUrl = `${apiUrl}/${source}.png?template=${encodeURIComponent(template)}&theme=${encodeURIComponent(theme)}`;

  // 2. Verify the card renders + capture the v0.11 content hash.
  const headers = {};
  if (apiKey) headers["authorization"] = `Bearer ${apiKey}`;
  const render = await fetch(imageUrl, { headers });
  if (!render.ok) {
    fail(`render failed: GET ${imageUrl} answered ${render.status} — is the source id valid?`);
  }
  const contentHash = render.headers.get("x-oghi-render") ?? "unknown";
  const cardBytes = Buffer.from(await render.arrayBuffer());
  if (cardBytes.length < 1024) {
    fail(`render suspiciously small (${cardBytes.length} bytes) — refusing to comment a broken card.`);
  }

  // 3. Sticky comment: find → patch, else create.
  const api = `https://api.github.com/repos/${repository}/issues/${prNumber}/comments`;
  const list = await fetch(api, {
    headers: {
      authorization: `Bearer ${githubToken}`,
      "user-agent": "oghi-card-action",
      accept: "application/vnd.github+json",
    },
  });
  if (!list.ok) fail(`could not list comments: ${list.status} ${await list.text().catch(() => "")}`);
  const comments = await list.json();
  const marker = `${RENDER_MARKER_PREFIX}${commentTag}-->`;
  const existing = comments.find((entry) => String(entry.body ?? "").includes(marker));

  const body = [
    `<!-- oghi-card:${commentTag} -->`,
    "### 🖼 oghi card preview",
    "",
    `![card](${imageUrl})`,
    "",
    `**Live URL** \`${imageUrl}\``,
    `**Content hash** \`${contentHash}\` — a changed hash means the pixels changed.`,
    "",
    "<sub>Rendered by the oghi card Action · v0.11 · re-runs refresh this comment instead of posting new ones.</sub>",
  ].join("\n");

  let commentUrl;
  if (existing) {
    commentUrl = `${api}/${existing.id}`;
  } else {
    commentUrl = api;
  }
  const save = await fetch(commentUrl, {
    method: existing ? "PATCH" : "POST",
    headers: {
      authorization: `Bearer ${githubToken}`,
      "user-agent": "oghi-card-action",
      "content-type": "application/json",
      accept: "application/vnd.github+json",
    },
    body: JSON.stringify({ body }),
  });
  if (!save.ok) fail(`could not ${existing ? "update" : "create"} the comment: ${save.status} ${await save.text().catch(() => "")}`);

  console.log(
    existing
      ? `::notice::card comment refreshed on PR #${prNumber} (hash ${contentHash})`
      : `::notice::card comment posted on PR #${prNumber} (hash ${contentHash})`,
  );
}

main().catch((err) => fail(err?.stack ?? String(err)));
