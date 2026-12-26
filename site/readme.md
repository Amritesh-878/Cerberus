# Cerberus website

One static page with a working demo of the Cerberus window. No build step and no dependencies: open
`index.html`, or serve this folder from any static host.

The idea of the page: Cerberus types the prompt, you press Enter. The prompt under the demo window types the
next step and waits, so pressing Enter again and again walks through all six demos.

| File | What it is |
|---|---|
| `js/kit.js` | Shared helpers, the eight account colours, the page's events and whether anyone is there |
| `js/app.js` | The demo window: tabs, limits, messages, tasks, search, services and restarts |
| `js/pieces.js` | The crash: takes the visible page apart, piece by piece |
| `js/breaks.js` | The six ways it can break, dealt like a deck of cards |
| `js/rubble.js` | The pile the pieces make, and the way back |
| `js/heads.js` | The three heads on the window's edge |
| `js/deck.js` | The prompt, its commands, the feature keys, key sounds and the eight finds |
| `js/board.js` | The keyboard of shortcuts |
| `js/page.js` | The files nobody reads, download tabs and copy buttons |
| `css/style.css` | The page and the window, in the app's own colours |
| `css/noscript.css` | The page without JavaScript: only its text |
| `img/preview.png` | The picture that link previews show, 1200 by 630 |
| `404.html` | The page for an address that isn't there |
| `fonts/` | IBM Plex Sans, SIL Open Font License |

What the page says about the app comes from the repo's guide, and the shortcuts
in `js/board.js` from `docs/guide/shortcuts.md`. Change them here when they change there.

The guide's pages are built from `docs/guide.md` and `docs/guide/` into `site/guide/`, along with
`sitemap.xml` and the cards in `embeds/`, which Discord shows for a link to the site. Git ignores all of
them. Run `node scripts/siteGuide.js` to see them here. What the cards say is in `scripts/siteEmbed.js`.

Every page has a content policy that allows only the site's own files. A `style` attribute or an inline
script does nothing, so scripts set styles through `el.style`.

`.github/workflows/site.yml` runs the same script and puts the site on GitHub Pages when a change reaches main. Reverting a change deploys the older site
only while that workflow is still there. To take the site down, unpublish it in the repo's Pages
settings and check that the address is gone.
