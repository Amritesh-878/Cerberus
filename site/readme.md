# Cerberus website

One static page with a working demo of the Cerberus window. No build step and no dependencies: open
`index.html`, or serve this folder from any static host.

The idea of the page: Cerberus types, you press Enter. The prompt under the demo window types the
next step and waits, so pressing Enter again and again walks through all six demos.

| File | What it is |
|---|---|
| `js/kit.js` | Shared helpers, the eight account colours and the page's events |
| `js/app.js` | The demo window: tabs, limits, messages, tasks, search, services and restarts |
| `js/rubble.js` | The crash: the page breaks, falls into a pile and is put back |
| `js/heads.js` | The three heads on the window's edge |
| `js/deck.js` | The prompt, its commands, the feature keys, key sounds and the eight finds |
| `js/board.js` | The keyboard of shortcuts |
| `js/page.js` | The files nobody reads, download tabs and copy buttons |
| `css/style.css` | The page and the window, in the app's own colours |
| `fonts/` | IBM Plex Sans, SIL Open Font License |

What the page says about the app comes from the repo's guide, and the shortcuts
in `js/board.js` from `docs/guide/shortcuts.md`. Change them here when they change there.

The guide's pages are built from `docs/guide.md` and `docs/guide/` into `site/guide/`, which git
ignores. Run `node scripts/siteGuide.js` to see them here. `.github/workflows/site.yml` does the same
and puts the site on GitHub Pages when a change reaches main. Reverting a change deploys the older site
only while that workflow is still there. To take the site down, unpublish it in the repo's Pages
settings and check that the address is gone.
