# @thencee/ui

Thencee's design system: tokens and component stylesheets in plain CSS. It imports nothing from `apps/mac` and needs no Tailwind, so any React or Next.js app can use it.

## Commands

Run these from the repository root.

- `bun run gallery` regenerates the tokens and opens the gallery at `http://127.0.0.1:5180/`. Add `?theme=light` or `?theme=dark` to pin a theme.
- `bun packages/thencee-ui/scripts/build-tokens.ts` writes `src/tokens.css` from `src/registry.ts` and prints contrast pairs below WCAG AA. Add `--check` to fail when `tokens.css` is stale.

## Tokens

`src/registry.ts` is the only source. Never edit `src/tokens.css` by hand.

- Tier 1 holds raw values: type, space, icons, layout, layers, opacity, control heights, radius, focus ring width, motion, and twelve-step color scales per theme.
- Borders are gray steps 6 to 8, kept close to the app background so tone between surfaces does more of the separating than lines do.
- Radius has a scale (`--radius-sm` to `--radius-xl`, plus `--radius-full`) and two roles mapped onto it, `--radius-control` and `--radius-block`. [Shape](#shape) says which one a component takes. `--curve-inset` adds inline padding inside pills so labels clear the curve.
- Tier 2 holds semantic tokens such as `--bg-app` and `--fg-muted`. Each one points at a raw step. A few, such as `--bg-panel` and `--border-focus`, point at a different step in dark.
- Tier 3 holds component tokens such as `--switch-thumb`. Add one only when a component cannot use a semantic token.

Tokens live on `:root`. The theme follows `prefers-color-scheme`. Set `data-theme="light"` or `data-theme="dark"` to override it.

## Shape

Every component takes its radius from what it is, never from taste. New components follow the same rule.

- **Pill**, `--radius-control`: one line at control height. Buttons, icon buttons, fields, search, select triggers, segmented controls, badges, and one-line sidebar items, menu items and list rows.
- **Rounded**, `--radius-block` (12px): anything taller than one line or holding content. Two-line list rows, cards, textareas, code blocks and banners. Tooltips and inline marks take `--radius-sm`, menus and toasts `--radius-lg`, dialogs `--radius-xl`.
- A component that can be either defaults to one line and takes a modifier for more, as `.th-list__item--multiline` does. A pill never holds two lines.
- Nested shapes stay concentric: the outer radius is the inner radius plus the gap. That is why a menu's `--radius-lg` is half of `--control-sm` plus its padding.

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

The gallery shows every state at once with `data-force="hover"`, `data-force="active"`, or `data-force="focus"`. Use `data-force` only in the gallery.

Variables that start with `--_`, such as `--_bg` in `button.css`, are private to one stylesheet.
