# @thencee/ui

Thencee's design system: tokens and component stylesheets in plain CSS. It imports nothing from `apps/mac` and needs no Tailwind, so any React or Next.js app can use it.

## Commands

Run these from the repository root.

- `bun run gallery` regenerates the tokens and opens the gallery at `http://127.0.0.1:5180/`. Add `?theme=light` or `?theme=dark` to pin a theme.
- `bun packages/thencee-ui/scripts/build-tokens.ts` writes `src/tokens.css` from `src/registry.ts`, prints text contrast pairs below WCAG AA, and prints surface steps too flat to separate without a line. Add `--check` to fail when `tokens.css` is stale.
- `bun packages/thencee-ui/scripts/check-proof.ts <gallery url>` measures the Memories proof frames in a running gallery. It fails when toggling the banner moves any other element, when anything overflows its region, or when a frame uses a class from outside the package.

The gallery header switches the theme and the contrast mode. `?theme=dark` and `?contrast=more` pin them in the URL. `bun packages/thencee-ui/scripts/check-focus-layout.mjs <gallery url>` focuses every focusable element in the gallery and fails if focus moves any box.

## Tokens

`src/registry.ts` is the only source. Never edit `src/tokens.css` by hand.

- Tier 1 holds raw values: type, space, icons, layout, layers, opacity, control heights, radius, motion, and twelve-step color scales per theme.
- Radius has a scale (`--radius-sm` to `--radius-xl`, plus `--radius-full`) and two roles mapped onto it, `--radius-control` and `--radius-block`. [Shape](#shape) says which one a component takes. `--curve-inset` adds inline padding inside pills so labels clear the curve.
- Tier 2 holds semantic tokens such as `--bg-app` and `--fg-muted`. Each one points at a raw step. A few, such as `--bg-app` and `--bg-panel`, point at a different step in dark.
- Focus is four tokens from `focusStyle` in the registry: `--focus-ring` and `--focus-offset` outside controls, and `--focus-fill` and `--focus-row` inside rows and sidebar items. Rows and sidebar items lay `--bg-tint-strong` over their own fill, a step above hover and the current item; buttons and fields take a soft 1px ring. Components draw focus only for `:focus-visible`, and only with outline, background and box-shadow, so it never moves layout.
- Tier 3 holds component tokens such as `--switch-thumb`. Add one only when a component cannot use a semantic token.

Tokens live on `:root`. The theme follows `prefers-color-scheme` and the contrast mode follows `prefers-contrast`. Set `data-theme="light"` or `data-theme="dark"`, or `data-contrast="more"` or `data-contrast="standard"`, on the root or on any element to override them for its subtree.

## Surface first

Tone separates regions and shows what is a control. A border is the exception, and every component follows the same rule.

- **Surfaces are opaque**: `--bg-app` for the window frame, `--bg-subtle` for the sidebar, `--bg-content` for the content sheet, `--bg-card` for cards, `--bg-panel` for overlays. In both themes the frame and sidebar share the darker tone and the content rests on a lighter sheet: a soft gray under white in light, the darkest tone under a step lighter in dark. Overlays also take `--shadow-md` or `--shadow-lg`. In dark the overlay is the lightest surface, so its tone is its edge; in light it is white, so its shadow is.
- **Fills are two tints**, a flat layer of ink over whatever surface is beneath: white in dark, the gray text color in light. `--bg-tint` (6%) is hover on rows, menu items and ghost buttons, the fill of fields, select triggers and code, the resting fill of secondary buttons, segmented tracks and badges, and the current sidebar item. `--bg-tint-strong` (8% in dark, 9% in light, so the step reads the same) is pressed, and hover on anything that already rests on the tint. A hovered selected row lays `--bg-tint` over `--bg-selected`.
- **Cards are open in light.** A card or grouped block (`.th-card`, `.th-dl`, a quote or table in prose) takes `--bg-card` and `--border-card`. In light the card has no fill, so the white sheet shows inside the 6% line; in dark it is the lighter fill with no line. Never wrap cards in a gray area. Code stays a tinted well, like a field.
- **A control's edge is `--border-edge`.** It is transparent, so the shape keeps its size, and it draws when the person asks for more contrast.
- **A visible line is allowed only** for focus, for an error (`--border-danger`), as a table header rule, as a divider inside a card, panel or menu, as the edge of a card in light, and under more contrast. The header rule and dividers are `--border-subtle` and the card edge is `--border-card`, both a 6% tint of the same ink as the fills. Fields, dialogs and menus have no outline at standard contrast, and neither does a card in dark; tone separates them. A thematic break an author wrote in prose stays a line. Name the reason in a comment where you draw a line.
- `surfaceSteps` in the registry lists every pair of neighbors that tone must separate. Add a new pair there when a component puts two surfaces side by side; the build reports it if the step is too flat.

## Shape

Every component takes its radius from what it is, never from taste. New components follow the same rule.

- **Pill**, `--radius-control`: one line at control height. Buttons, icon buttons, fields, search, select triggers, segmented controls, badges, and one-line sidebar items, menu items and list rows.
- **Rounded**, `--radius-block` (12px): anything taller than one line or holding content. Two-line list rows, cards, textareas, code blocks and banners. Tooltips and inline marks take `--radius-sm`, menus and toasts `--radius-lg`, dialogs `--radius-xl`.
- A component that can be either defaults to one line and takes a modifier for more, as `.th-list__item--multiline` does. A pill never holds two lines.
- Nested shapes stay concentric: the outer radius is the inner radius plus the gap. That is why a menu's `--radius-lg` is half of `--control-sm` plus its padding.

## Layout

Layout owns spacing. Regions have fixed sizes, and nothing sets an outer margin, so pieces compose without extra space.

- `th-app` paints the window frame, which the sidebar shares, sizes the sidebar and insets the content region as a sheet on the frame. It also starts the sidebar one toolbar height down, under the title bar.
- `th-page` fixes the header slot and the banner slot and scrolls the body, on the content surface. The banner slot is reserved when empty, so a warning or error moves nothing.
- `th-split` fixes the list width and scrolls each pane on its own. Put `th-split` on the header slot as well to line toolbars up with the panes.
- `th-stack` and `th-row` set the gap between their children from the spacing scale, through `--gap-*` modifiers.
- `th-reading` sets the measure, centers itself and owns the inset around it and the gap between its blocks.
- Regions never pad their content. The piece that fills a region insets itself: a toolbar, a list, an empty state or a reading column. Components pad only their own insides.
- `th-prose` is the one exception that spaces its own children, because Markdown arrives as bare elements.

## Fonts

`index.css` imports `fonts.css`, which loads every face from the package's dependencies, so nothing needs installing. All three are under the SIL Open Font License.

- `--font-display` is Inter Display, for titles and headings. It is Inter's variable file from `@fontsource-variable/inter` with the optical size axis set to 32, the same file the app's "Orka Display Inter" uses.
- `--font-body` is Inter Variable.
- `--font-mono` is Geist Mono Variable from `@fontsource-variable/geist-mono`, for identifiers, paths, counts and code, never running prose. Inline `<code>` takes the surrounding size times `--font-mono-scale`, 0.96, so a command reads the same size as the Inter around it.

## Component class names

Import `@thencee/ui/index.css`, or import `@thencee/ui/fonts.css`, `@thencee/ui/tokens.css` and single files from `@thencee/ui/components/`. Each component has one file.

- **Block.** `th-` plus the component name: `.th-button`, `.th-sidebar`.
- **Element.** Two underscores: `.th-button__spinner`, `.th-sidebar__item`.
- **Modifier.** Two hyphens, for a variant or a size that the markup chooses: `.th-button--primary`, `.th-button--sm`.
- **State.** Never a class. Use the native pseudo-class or the attribute that Radix and ARIA already set.

| State          | Selector                                                       |
| -------------- | -------------------------------------------------------------- |
| Hover, pressed | `:hover`, `:active`, and `[data-highlighted]` in menus         |
| Focus          | `:focus-visible`, and `:focus-within` on field wrappers        |
| Disabled       | `:disabled`, `[data-disabled]`, `[aria-disabled=true]`         |
| On, open       | `[data-state=checked]`, `[data-state=on]`, `[data-state=open]` |
| Selected       | `[aria-selected=true]`, `[data-state=selected]`                |
| Current page   | `[aria-current=page]`                                          |
| Error          | `[aria-invalid=true]`                                          |
| Loading        | `[aria-busy=true]`                                             |

The gallery shows every state at once with `data-force="hover"`, `data-force="active"`, or `data-force="focus"`. Use it only in the gallery.

Variables that start with `--_`, such as `--_bg` in `button.css`, are private to one stylesheet.
