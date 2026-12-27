// The cards Discord shows for links to the website and its guide, as the JSON files the pages point to.
import {
  ActionRow,
  Container,
  h,
  LinkButton,
  LinkMenuItem,
  MediaGallery,
  MediaGalleryItem,
  OverflowMenu,
  OverflowMenuGroup,
  Section,
  Separator,
  TextDisplay,
  Thumbnail,
  toComponentEmbedJson,
} from "discord-component-embed";

export const ORIGIN = "https://cerberus.amritesh.net";
const REPO = "https://github.com/Amritesh-878/Cerberus";
const ACCENT = 0xd97757;

/** The address of a guide page; the contents have the folder's own. @param {string} name */
export const guideUrl = (name) =>
  `${ORIGIN}/guide/${name === "index" ? "" : `${name}.html`}`;

/** Where a page's card is, from the site's root. @param {string} name */
export const embedPath = (name) => `embeds/${name}.json`;

/** Text that Discord shows as it is, with no formatting of its own. @param {string} text */
const plain = (text) => text.replace(/[\\`*_~|[\]<>#]/g, "\\$&");

/** @param {string} url @param {string} label */
const button = (url, label) => h(LinkButton, { url, label });

/** @param {string} url @param {string} label @param {string} description */
const item = (url, label, description) =>
  h(LinkMenuItem, { url, label, description });

/** The menu behind the three dots: how to install on each system, then the project's pages. */
const more = () =>
  h(
    OverflowMenu,
    null,
    h(
      OverflowMenuGroup,
      { label: "Install" },
      item(`${guideUrl("install")}#windows`, "Windows", "The installer"),
      item(`${guideUrl("install")}#macos`, "macOS", "Preview, Apple silicon"),
      item(
        `${guideUrl("install")}#linux`,
        "Linux",
        "Preview, AppImage or .deb",
      ),
    ),
    h(
      OverflowMenuGroup,
      { label: "Project" },
      item(`${REPO}/releases`, "All releases", "What changed in each version"),
      item(`${REPO}/issues`, "Report a problem", "GitHub issues"),
    ),
  );

/** A linked title and a sentence, beside the icon. @param {string} title @param {string} url @param {string} text */
const heading = (title, url, text) =>
  h(
    Section,
    {
      accessory: h(Thumbnail, {
        url: `${ORIGIN}/img/cerberus-icon.png`,
        description: "The Cerberus icon",
      }),
    },
    h(TextDisplay, null, `# [${plain(title)}](${url})\n${plain(text)}`),
  );

/** The rows of the website's card, from top to bottom. */
function homeRows() {
  /** @param {string} page @param {string} name @param {string} text */
  const line = (page, name, text) =>
    `**[${name}](${guideUrl(page)})**: ${text}`;
  return [
    heading(
      "Cerberus",
      `${ORIGIN}/`,
      "A free desktop terminal for running Claude Code on several of your own accounts, side by side.",
    ),
    h(
      MediaGallery,
      null,
      h(MediaGalleryItem, {
        url: `${ORIGIN}/img/preview.png`,
        description: "The Cerberus window with a planner and its coder",
      }),
    ),
    h(Separator, null),
    h(
      TextDisplay,
      null,
      [
        line(
          "limits",
          "Limits",
          "when one account runs out, move the chat to another.",
        ),
        line(
          "messages",
          "Messages",
          "chats on two accounts can write to each other, once you approve it.",
        ),
        line("tasks", "Tasks", "plan in one chat, build in another."),
      ].join("\n"),
    ),
    h(
      ActionRow,
      null,
      button(`${REPO}/releases/latest`, "Download"),
      button(guideUrl("index"), "Guide"),
      button(REPO, "GitHub"),
      more(),
    ),
  ];
}

/** The rows of a guide page's card. @param {{ name: string, title: string, lead: string }} page */
function guideRows({ name, title, lead }) {
  const first = /^.*?[.!?](?=\s|$)/.exec(lead)?.[0] ?? lead;
  return [
    heading(title, guideUrl(name), first),
    h(
      ActionRow,
      null,
      name === "index"
        ? button(`${ORIGIN}/`, "Website")
        : button(guideUrl("index"), "All pages of the guide"),
    ),
  ];
}

/** @param {ReturnType<typeof h>[]} rows */
const card = (rows) =>
  toComponentEmbedJson(h(Container, { accentColor: ACCENT }, ...rows));

/**
 * Every card's file by its path from the site's root.
 * @param {{ name: string, title: string, lead: string }[]} pages the guide's, with its contents as "index"
 * @returns {Map<string, string>}
 */
export function buildEmbeds(pages) {
  const files = new Map([[embedPath("home"), card(homeRows())]]);
  for (const page of pages)
    files.set(embedPath(`guide/${page.name}`), card(guideRows(page)));
  return files;
}
